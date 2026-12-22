use crate::content_meta::ContentMetadata;
use crate::download::{download_file_with_checksum, Checksum};
use crate::error::{AppError, Result};
use crate::http::{ensure_success, get_json};
use crate::models::{
    ContentEntry, Loader, ProgressEvent, ProjectCategory, ProjectHit, SearchFilters,
};
use crate::providers::common;
use futures_util::{stream, StreamExt, TryStreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use tauri::{AppHandle, Emitter};

#[derive(Deserialize)]
struct SearchResponse {
    hits: Vec<SearchHit>,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
struct SearchHit {
    project_id: String,
    slug: String,
    title: String,
    description: String,
    author: String,
    #[serde(default)]
    icon_url: Option<String>,
    downloads: u64,
    #[serde(default)]
    follows: u64,
    project_type: String,
    #[serde(default)]
    versions: Vec<String>,
}

#[tauri::command]
pub async fn search_modrinth(
    query: String,
    project_type: String,
    version_id: Option<String>,
    loader: Option<Loader>,
    offset: Option<u32>,
    index: Option<String>,
    filters: Option<SearchFilters>,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<ProjectHit>> {
    let index = match index.as_deref() {
        Some("downloads") => "downloads",
        Some("follows") => "follows",
        Some("newest") => "newest",
        Some("updated") => "updated",
        _ => "relevance",
    };
    let mut facets = vec![json!([format!("project_type:{project_type}")])];
    if let Some(version) = version_id.filter(|value| !value.is_empty()) {
        facets.push(json!([format!("versions:{version}")]));
    }
    if project_type == "mod" {
        if let Some(loader) = loader {
            facets.push(json!([format!("categories:{}", loader_name(loader))]));
        }
    }
    push_search_facets(&mut facets, filters);
    let response = state
        .client
        .get("https://api.modrinth.com/v2/search")
        .query(&[
            ("query", query),
            ("limit", "24".into()),
            ("offset", offset.unwrap_or(0).to_string()),
            ("index", index.into()),
            ("facets", serde_json::to_string(&facets)?),
        ])
        .send()
        .await?;
    let response: SearchResponse = ensure_success(response, "Recherche Modrinth")
        .await?
        .json()
        .await?;
    Ok(response
        .hits
        .into_iter()
        .map(|hit| ProjectHit {
            project_id: hit.project_id,
            slug: hit.slug,
            title: hit.title,
            description: hit.description,
            author: hit.author,
            icon_url: hit.icon_url,
            downloads: hit.downloads,
            follows: hit.follows,
            project_type: hit.project_type,
            versions: hit.versions,
            provider: Some("modrinth".into()),
            distribution_blocked: false,
        })
        .collect())
}

pub(crate) fn loader_name(loader: Loader) -> &'static str {
    match loader {
        Loader::Fabric => "fabric",
        Loader::Quilt => "quilt",
        Loader::Forge => "forge",
        Loader::Neoforge => "neoforge",
        Loader::Vanilla => "vanilla",
        Loader::Horizon => "horizon",
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthVersion {
    pub id: String,
    pub name: String,
    pub version_number: String,
    pub version_type: String,
    pub date_published: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    #[serde(default)]
    pub file_name: Option<String>,
}

fn version_summary(version: &Value) -> ModrinthVersion {
    ModrinthVersion {
        id: version["id"].as_str().unwrap_or_default().into(),
        name: version["name"].as_str().unwrap_or_default().into(),
        version_number: version["version_number"]
            .as_str()
            .unwrap_or_default()
            .into(),
        version_type: version["version_type"].as_str().unwrap_or("release").into(),
        date_published: version["date_published"]
            .as_str()
            .unwrap_or_default()
            .into(),
        game_versions: serde_json::from_value(version["game_versions"].clone()).unwrap_or_default(),
        loaders: serde_json::from_value(version["loaders"].clone()).unwrap_or_default(),
        file_name: version["files"]
            .as_array()
            .and_then(|files| {
                files
                    .iter()
                    .find(|file| file["primary"] == true)
                    .or_else(|| files.first())
            })
            .and_then(|file| file["filename"].as_str())
            .map(str::to_string),
    }
}

async fn compatible_versions(
    state: &crate::AppState,
    instance: &crate::models::Instance,
    project_id: &str,
    project_type: &str,
) -> Result<Vec<Value>> {
    let mut request = state
        .client
        .get(format!(
            "https://api.modrinth.com/v2/project/{project_id}/version"
        ))
        .query(&[(
            "game_versions",
            serde_json::to_string(&json!([instance.version_id]))?,
        )]);
    if project_type == "mod" {
        if instance.loader == Loader::Horizon {
            return Err(AppError::new(
                "Horizon n’exécute pas les mods Java de Modrinth",
            ));
        }
        if instance.loader == Loader::Vanilla {
            return Err(AppError::new(
                "Un modloader est requis pour installer ce mod",
            ));
        }
        request = request.query(&[(
            "loaders",
            serde_json::to_string(&json!([loader_name(instance.loader)]))?,
        )]);
    }
    ensure_success(request.send().await?, "Recherche d’une version compatible")
        .await?
        .json()
        .await
        .map_err(Into::into)
}

fn select_version(
    versions: Vec<Value>,
    version_id: Option<&str>,
    project_title: &str,
) -> Result<Value> {
    if let Some(selected) = version_id {
        return versions
            .into_iter()
            .find(|version| version["id"].as_str() == Some(selected))
            .ok_or_else(|| {
                AppError::new(format!(
                    "La version sélectionnée de {project_title} n’est pas compatible avec cette instance"
                ))
            });
    }
    versions
        .into_iter()
        .next()
        .ok_or_else(|| AppError::new(format!("Aucune version compatible pour {project_title}")))
}

struct InstallJob {
    project: Value,
    version: Value,
    project_type: String,
    /// Version explicitement demandée (entrée du pack ou dépendance épinglée).
    pinned: bool,
}

fn ensure_version_compatible(
    version: &Value,
    instance: &crate::models::Instance,
    project_type: &str,
    project_title: &str,
) -> Result<()> {
    if project_type == "mod" && instance.loader == Loader::Vanilla {
        return Err(AppError::new(
            "Un modloader est requis pour installer ce mod",
        ));
    }
    let game_compatible = version["game_versions"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|game| game.as_str() == Some(instance.version_id.as_str()));
    let loader_compatible = project_type != "mod"
        || version["loaders"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|loader| loader.as_str() == Some(loader_name(instance.loader)));
    if game_compatible && loader_compatible {
        Ok(())
    } else {
        Err(AppError::new(format!(
            "La version sélectionnée de {project_title} n’est pas compatible avec cette instance"
        )))
    }
}

async fn project_version(
    state: &crate::AppState,
    instance: &crate::models::Instance,
    project_id: &str,
    requested_version: Option<&str>,
) -> Result<(Value, Value)> {
    let project_url = format!("https://api.modrinth.com/v2/project/{project_id}");
    let project_request = get_json(&state.client, &project_url);
    if let Some(version_id) = requested_version {
        let version_url = format!("https://api.modrinth.com/v2/version/{version_id}");
        let version_request = get_json(&state.client, &version_url);
        let (project, version): (Value, Value) =
            tokio::try_join!(project_request, version_request)?;
        let project_type = project["project_type"].as_str().unwrap_or("mod");
        if project_type == "modpack" {
            return Err(AppError::new(
                "Les modpacks s’installent depuis leur page avec le bouton dédié",
            ));
        }
        ensure_version_compatible(
            &version,
            instance,
            project_type,
            project["title"].as_str().unwrap_or(project_id),
        )?;
        return Ok((project, version));
    }
    let project: Value = project_request.await?;
    let project_type = project["project_type"].as_str().unwrap_or("mod");
    if project_type == "modpack" {
        return Err(AppError::new(
            "Les modpacks s’installent depuis leur page avec le bouton dédié",
        ));
    }
    let title = project["title"].as_str().unwrap_or(project_id);
    let versions = compatible_versions(state, instance, project_id, project_type).await?;
    let version = select_version(versions, None, title)?;
    Ok((project, version))
}

#[tauri::command]
pub async fn list_modrinth_versions(
    project_id: String,
    instance_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<ModrinthVersion>> {
    let instance = state.store.instance(&instance_id)?;
    let project: Value = get_json(
        &state.client,
        &format!("https://api.modrinth.com/v2/project/{project_id}"),
    )
    .await?;
    let project_type = project["project_type"].as_str().unwrap_or("mod");
    if project_type == "modpack" {
        return Err(AppError::new(
            "Les modpacks ne s’installent pas dans une instance",
        ));
    }
    Ok(
        compatible_versions(&state, &instance, &project_id, project_type)
            .await?
            .iter()
            .map(version_summary)
            .collect(),
    )
}

#[tauri::command]
pub async fn install_modrinth_project(
    project_id: String,
    instance_id: String,
    version_id: Option<String>,
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<ContentEntry> {
    install_modrinth(project_id, instance_id, version_id, app, &state).await
}

pub(crate) async fn install_modrinth(
    project_id: String,
    instance_id: String,
    version_id: Option<String>,
    app: AppHandle,
    state: &crate::AppState,
) -> Result<ContentEntry> {
    let mut visited = std::collections::HashSet::new();
    let mut jobs = Vec::new();
    let existing = resolve_project_tree(
        &state,
        &instance_id,
        &project_id,
        version_id.as_deref(),
        &mut visited,
        &mut jobs,
    )
    .await?;
    if jobs.is_empty() {
        return existing.ok_or_else(|| AppError::new("Ce contenu est déjà installé"));
    }
    // La racine est poussée en dernier par `resolve_project_tree` : on compare
    // les entrées à son identifiant Modrinth réel, pas au slug demandé.
    let main_id = jobs
        .last()
        .map(|job| job.project["id"].as_str().unwrap_or_default().to_string())
        .unwrap_or_default();
    // Un même projet peut arriver deux fois (entrée du pack par slug + dépendance
    // épinglée par identifiant) : un seul job par projet, la version épinglée gagne.
    let resolved_jobs = std::mem::take(&mut jobs);
    for job in resolved_jobs {
        let project_id = job.project["id"].as_str().unwrap_or_default().to_string();
        let Some(index) = jobs
            .iter()
            .position(|item| item.project["id"].as_str().unwrap_or_default() == project_id)
        else {
            jobs.push(job);
            continue;
        };
        if jobs[index].version["id"] == job.version["id"] {
            continue;
        }
        if job.pinned && !jobs[index].pinned {
            jobs[index] = job;
        }
    }
    let targets: Vec<(String, String)> = jobs
        .iter()
        .map(|job| {
            (
                job.project_type.clone(),
                job.project["id"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    let total = jobs.len();
    let concurrency = state.store.settings()?.download_concurrency.clamp(1, 32);
    let completed = std::sync::Arc::new(AtomicUsize::new(0));
    let _ = app.emit(
        "download-progress",
        ProgressEvent {
            operation: "content",
            label: "Installation des contenus",
            current: 0,
            total: total as u64,
        },
    );
    let state_ref = &state;
    let instance_id_ref = instance_id.as_str();
    let entries = stream::iter(jobs.into_iter().map(|job| {
        let app = app.clone();
        let completed = completed.clone();
        async move {
            let entry = install_version(
                state_ref,
                instance_id_ref,
                &job.project,
                &job.version,
                &job.project_type,
            )
            .await?;
            let current = completed.fetch_add(1, Ordering::Relaxed) + 1;
            let _ = app.emit(
                "download-progress",
                ProgressEvent {
                    operation: "content",
                    label: "Installation des contenus",
                    current: current as u64,
                    total: total as u64,
                },
            );
            Ok::<ContentEntry, AppError>(entry)
        }
    }))
    .buffer_unordered(concurrency)
    .try_collect::<Vec<_>>()
    .await?;
    if let Err(error) =
        crate::providers::cross::remove_duplicates(&state, &instance_id, "modrinth", &targets).await
    {
        tracing::warn!("Déduplication inter-plateformes ignorée : {error}");
    }
    entries
        .into_iter()
        .find(|entry| entry.project_id.as_deref() == Some(main_id.as_str()))
        .or(existing)
        .ok_or_else(|| AppError::new("Contenu installé mais introuvable"))
}

fn resolve_project_tree<'a>(
    state: &'a crate::AppState,
    instance_id: &'a str,
    project_id: &'a str,
    version_id: Option<&'a str>,
    visited: &'a mut std::collections::HashSet<String>,
    jobs: &'a mut Vec<InstallJob>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Option<ContentEntry>>> + Send + 'a>>
{
    Box::pin(async move {
        if !visited.insert(project_id.to_string()) {
            return Ok(None);
        }
        if let Some(installed) = common::installed_content(
            &state.store,
            instance_id,
            "modrinth",
            project_id,
            version_id,
        ) {
            return Ok(Some(installed));
        }
        let instance = state.store.instance(instance_id)?;
        let (project, version) = project_version(state, &instance, project_id, version_id).await?;
        // Le manifeste du pack passe des slugs : on revérifie avec l'ID Modrinth réel
        // que la version ciblée n'est pas déjà installée.
        let real_id = project["id"].as_str().unwrap_or(project_id).to_string();
        if let Some(target_version) = version["id"].as_str() {
            if let Some(installed) = common::installed_content(
                &state.store,
                instance_id,
                "modrinth",
                &real_id,
                Some(target_version),
            ) {
                return Ok(Some(installed));
            }
        }
        let project_type = project["project_type"]
            .as_str()
            .unwrap_or("mod")
            .to_string();
        for dependency in version["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|dependency| dependency["dependency_type"] == "required")
        {
            let Some(dependency_id) = dependency["project_id"].as_str() else {
                continue;
            };
            resolve_project_tree(
                state,
                instance_id,
                dependency_id,
                dependency["version_id"].as_str(),
                visited,
                jobs,
            )
            .await?;
        }
        jobs.push(InstallJob {
            project,
            version,
            project_type,
            pinned: version_id.is_some(),
        });
        Ok(None)
    })
}

async fn install_version(
    state: &crate::AppState,
    instance_id: &str,
    project: &Value,
    version: &Value,
    project_type: &str,
) -> Result<ContentEntry> {
    let files = version["files"]
        .as_array()
        .ok_or_else(|| AppError::new("Publication Modrinth sans fichier"))?;
    let file = files
        .iter()
        .find(|file| file["primary"] == true)
        .or_else(|| files.first())
        .ok_or_else(|| AppError::new("Publication Modrinth sans fichier"))?;
    let file_name = file["filename"]
        .as_str()
        .ok_or_else(|| AppError::new("Nom de fichier Modrinth absent"))?;
    if file_name.contains(['/', '\\']) {
        return Err(AppError::new("Nom de fichier distant dangereux"));
    }
    let folder = match project_type {
        "mod" => "mods",
        "resourcepack" => "resourcepacks",
        "shader" => "shaderpacks",
        _ => return Err(AppError::new("Type de contenu non pris en charge")),
    };
    let game_dir = state.store.game_dir(instance_id);
    let destination = game_dir.join(folder).join(file_name);
    let url = file["url"]
        .as_str()
        .ok_or_else(|| AppError::new("URL de téléchargement absente"))?;
    let checksum = file["hashes"]["sha512"]
        .as_str()
        .map(|hash| Checksum::Sha512(hash.to_string()))
        .or_else(|| {
            file["hashes"]["sha1"]
                .as_str()
                .map(|hash| Checksum::Sha1(hash.to_string()))
        })
        .ok_or_else(|| AppError::new("Publication Modrinth sans checksum"))?;
    download_file_with_checksum(
        &state.client,
        url,
        &destination,
        Some(&checksum),
        None,
        "content",
        project["title"].as_str().unwrap_or(file_name),
    )
    .await?;
    common::remove_previous_versions(
        &state.store.instance_dir(instance_id),
        folder,
        "modrinth",
        project["id"].as_str().unwrap_or(""),
        file_name,
    );
    let metadata = ContentMetadata {
        project_id: project["id"].as_str().unwrap_or("").into(),
        project_title: project["title"].as_str().unwrap_or(file_name).into(),
        version_id: version["id"].as_str().unwrap_or("").into(),
        icon_url: project["icon_url"].as_str().map(str::to_string),
        provider: Some("modrinth".into()),
    };
    crate::content_meta::write(
        &state.store.instance_dir(instance_id),
        folder,
        file_name,
        &metadata,
    )?;
    Ok(ContentEntry {
        file_name: file_name.into(),
        kind: project_type.into(),
        enabled: true,
        size: destination.metadata()?.len(),
        modified_at: chrono::Utc::now(),
        project_id: Some(metadata.project_id),
        project_title: Some(metadata.project_title),
        version_id: Some(metadata.version_id),
        icon_url: metadata.icon_url,
        provider: metadata.provider,
        legacy: false,
    })
}

fn facet_token(value: &str) -> Option<String> {
    let normalized = value.trim().to_ascii_lowercase();
    if normalized.is_empty() || normalized.len() > 64 {
        return None;
    }
    normalized
        .chars()
        .all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || character == '-'
                || character == '_'
        })
        .then_some(normalized)
}

fn push_search_facets(facets: &mut Vec<Value>, filters: Option<SearchFilters>) {
    let Some(filters) = filters else {
        return;
    };
    for category in filters
        .categories
        .iter()
        .filter_map(|value| facet_token(value))
        .take(16)
    {
        facets.push(json!([format!("categories:{category}")]));
    }
    if let Some(environment) =
        filters
            .environment
            .as_deref()
            .and_then(facet_token)
            .filter(|value| {
                matches!(
                    value.as_str(),
                    "client_and_server" | "client_only" | "server_only" | "singleplayer_only"
                )
            })
    {
        facets.push(json!([format!("environment:{environment}")]));
    }
    if filters.open_source == Some(true) {
        facets.push(json!(["open_source:true"]));
    }
    if let Some(min) = filters.min_downloads {
        facets.push(json!([format!("downloads:>={min}")]));
    }
    if let Some(max) = filters.max_downloads {
        facets.push(json!([format!("downloads:<={max}")]));
    }
}

fn safe_token(value: &str) -> String {
    value
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || *character == '-' || *character == '_'
        })
        .take(48)
        .collect()
}

fn modrinth_project_from_url(url: &str) -> Option<String> {
    let rest = url.split("/data/").nth(1)?;
    let token = rest.split('/').next()?.trim();
    (token.len() >= 4
        && token.len() <= 32
        && token
            .chars()
            .all(|character| character.is_ascii_alphanumeric()))
    .then(|| token.to_string())
}

const MRPACK_INDEX: &str = "modrinth.index.json";

fn projects_from_index(content: &str) -> Result<Vec<String>> {
    let index: Value = serde_json::from_str(content)
        .map_err(|_| AppError::new("Manifeste du modpack invalide"))?;
    let mut ids: Vec<String> = Vec::new();
    for file in index["files"].as_array().into_iter().flatten() {
        for download in file["downloads"].as_array().into_iter().flatten() {
            if let Some(id) = download.as_str().and_then(modrinth_project_from_url) {
                ids.push(id);
            }
        }
    }
    ids.sort();
    ids.dedup();
    Ok(ids)
}

fn read_mrpack_projects(archive: &Path) -> Result<Vec<String>> {
    let file = std::fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)?;
    let mut candidate: Option<(usize, String)> = None;
    for index in 0..zip.len() {
        let name = zip.by_index(index)?.name()?.to_string();
        if name == MRPACK_INDEX || name.ends_with(&format!("/{MRPACK_INDEX}")) {
            let depth = name.matches('/').count();
            if candidate.as_ref().is_none_or(|(best, _)| depth < *best) {
                candidate = Some((depth, name));
            }
        }
    }
    let (_, name) =
        candidate.ok_or_else(|| AppError::new("modrinth.index.json introuvable dans l’archive"))?;
    let entry = zip
        .by_name(&name)
        .map_err(|_| AppError::new("modrinth.index.json introuvable dans l’archive"))?;
    if entry.size() > crate::pack_index::MAX_INDEX_BYTES {
        return Err(AppError::new("Manifeste du modpack trop volumineux"));
    }
    let mut content = String::new();
    entry
        .take(crate::pack_index::MAX_INDEX_BYTES + 1)
        .read_to_string(&mut content)?;
    projects_from_index(&content)
}

pub async fn modpack_project_ids(
    client: &reqwest::Client,
    project_id: &str,
    work_dir: &Path,
) -> Result<crate::pack_index::PackScan> {
    let versions: Vec<Value> = get_json(
        client,
        &format!("https://api.modrinth.com/v2/project/{project_id}/version"),
    )
    .await?;
    let version = versions
        .first()
        .ok_or_else(|| AppError::new("Ce modpack n’a aucune publication"))?;
    let version_id = version["id"].as_str().unwrap_or_default().to_string();
    let files = version["files"]
        .as_array()
        .ok_or_else(|| AppError::new("Publication sans archive"))?;
    let file = files
        .iter()
        .find(|file| file["primary"] == true)
        .or_else(|| files.first())
        .ok_or_else(|| AppError::new("Publication sans archive"))?;
    let url = file["url"]
        .as_str()
        .filter(|url| url.starts_with("https://"))
        .ok_or_else(|| AppError::new("Archive du modpack non HTTPS"))?
        .to_string();
    // La taille est annoncée par l'API Modrinth : aucune requête supplémentaire.
    if file["size"]
        .as_u64()
        .is_some_and(|size| size > crate::pack_index::MAX_PACK_BYTES)
    {
        return Err(AppError::new(format!(
            "Archive du modpack trop volumineuse ({:.0} Mio)",
            file["size"].as_u64().unwrap_or_default() as f64 / 1_048_576.0
        )));
    }
    match crate::zip_remote::read_entry(
        client,
        &url,
        &[MRPACK_INDEX],
        crate::pack_index::MAX_INDEX_BYTES,
    )
    .await
    {
        (_, crate::zip_remote::RemoteOutcome::Found(bytes)) => {
            let content = String::from_utf8_lossy(&bytes);
            let ids = projects_from_index(&content)?;
            return Ok(crate::pack_index::PackScan {
                version_id,
                project_ids: ids,
                file_names: Vec::new(),
                blocked_mods: Vec::new(),
                blocked_complete: false,
            });
        }
        (_, crate::zip_remote::RemoteOutcome::TooLarge) => {
            return Err(AppError::new("Manifeste du modpack trop volumineux"));
        }
        (_, crate::zip_remote::RemoteOutcome::MissingEntry) => {
            return Err(AppError::new(
                "modrinth.index.json introuvable dans l’archive",
            ));
        }
        _ => {
            tracing::debug!(
                "Lecture partielle impossible pour le modpack Modrinth {project_id} : téléchargement complet"
            );
        }
    }
    std::fs::create_dir_all(work_dir)?;
    let archive = work_dir.join(format!(
        "modrinth-{}-{}.mrpack",
        safe_token(project_id),
        safe_token(&version_id)
    ));
    download_file_with_checksum(
        client,
        &url,
        &archive,
        None,
        None,
        "pack-scan",
        "Analyse du modpack",
    )
    .await?;
    if std::fs::metadata(&archive)?.len() > crate::pack_index::MAX_PACK_BYTES {
        let _ = std::fs::remove_file(&archive);
        return Err(AppError::new(
            "Archive du modpack trop volumineuse pour être analysée",
        ));
    }
    let ids = read_mrpack_projects(&archive);
    let _ = std::fs::remove_file(&archive);
    ids.map(|ids| crate::pack_index::PackScan {
        version_id,
        project_ids: ids,
        file_names: Vec::new(),
        blocked_mods: Vec::new(),
        blocked_complete: false,
    })
}

#[derive(Deserialize)]
struct CategoryTag {
    name: String,
    #[serde(default)]
    header: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    project_type: String,
}

pub async fn list_categories(
    client: &reqwest::Client,
    project_type: &str,
) -> Result<Vec<ProjectCategory>> {
    let response = client
        .get("https://api.modrinth.com/v2/tag/category")
        .send()
        .await?;
    let tags: Vec<CategoryTag> = ensure_success(response, "Catégories Modrinth")
        .await?
        .json()
        .await?;
    let mut categories: Vec<ProjectCategory> = tags
        .into_iter()
        .filter(|tag| tag.project_type == project_type)
        .map(|tag| ProjectCategory {
            id: tag.name.clone(),
            name: if tag.header.trim().is_empty() {
                tag.name.replace(['-', '_'], " ")
            } else {
                tag.header
            },
            icon_url: tag.icon,
        })
        .collect();
    categories.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
    Ok(categories)
}

pub async fn projects_by_ids(client: &reqwest::Client, ids: &[String]) -> Result<Vec<ProjectHit>> {
    let ids: Vec<&str> = ids
        .iter()
        .map(String::as_str)
        .filter(|id| !id.trim().is_empty())
        .take(64)
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let response = client
        .get("https://api.modrinth.com/v2/projects")
        .query(&[("ids", serde_json::to_string(&ids)?)])
        .send()
        .await?;
    let projects: Vec<Value> = ensure_success(response, "Projets Modrinth")
        .await?
        .json()
        .await?;
    Ok(projects
        .into_iter()
        .map(|project| ProjectHit {
            project_id: project["id"].as_str().unwrap_or_default().into(),
            slug: project["slug"].as_str().unwrap_or_default().into(),
            title: project["title"].as_str().unwrap_or_default().into(),
            description: project["description"].as_str().unwrap_or_default().into(),
            author: project["team"].as_str().unwrap_or_default().into(),
            icon_url: project["icon_url"].as_str().map(str::to_string),
            downloads: project["downloads"].as_u64().unwrap_or(0),
            follows: project["followers"].as_u64().unwrap_or(0),
            project_type: project["project_type"].as_str().unwrap_or("mod").into(),
            versions: project["game_versions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect(),
            provider: Some("modrinth".into()),
            distribution_blocked: false,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::{
        facet_token, modrinth_project_from_url, push_search_facets, select_version, version_summary,
    };
    use crate::content_meta::ContentMetadata;
    use crate::models::SearchFilters;
    use crate::providers::common::installed_content;
    use crate::store::Store;
    use serde_json::json;

    #[test]
    fn parses_project_ids_from_cdn_urls() {
        assert_eq!(
            modrinth_project_from_url(
                "https://cdn.modrinth.com/data/AABBCCDD/versions/xyz/Pack.mrpack"
            )
            .as_deref(),
            Some("AABBCCDD")
        );
        assert!(
            modrinth_project_from_url("https://github.com/a/b/releases/download/pack.jar")
                .is_none()
        );
        assert!(modrinth_project_from_url("https://cdn.modrinth.com/other/x").is_none());
    }

    #[test]
    fn builds_search_facets_from_filters() {
        let filters = SearchFilters {
            categories: vec!["adventure".into(), "Bad Value".into()],
            environment: Some("client_only".into()),
            open_source: Some(true),
            min_downloads: Some(1000),
            max_downloads: None,
        };
        let mut facets = vec![json!(["project_type:modpack"])];
        push_search_facets(&mut facets, Some(filters));
        let rendered = serde_json::to_string(&facets).unwrap();
        assert!(rendered.contains("categories:adventure"));
        assert!(!rendered.contains("Bad Value"));
        assert!(rendered.contains("environment:client_only"));
        assert!(rendered.contains("open_source:true"));
        assert!(rendered.contains("downloads:>=1000"));
        assert_eq!(facets.len(), 5);
    }

    #[test]
    fn rejects_invalid_facet_tokens() {
        assert!(facet_token("  Adventure ").is_some());
        assert!(facet_token("a b").is_none());
        assert!(facet_token("").is_none());
        assert!(facet_token(&"x".repeat(80)).is_none());
    }

    #[test]
    fn includes_primary_file_name() {
        let version = version_summary(&json!({
            "id": "v",
            "files": [
                {"primary": false, "filename": "a.jar"},
                {"primary": true, "filename": "b.jar"}
            ]
        }));
        assert_eq!(version.file_name.as_deref(), Some("b.jar"));
    }

    #[test]
    fn selects_latest_or_explicit_version() {
        let versions = || vec![json!({ "id": "new" }), json!({ "id": "old" })];
        assert_eq!(
            select_version(versions(), None, "Sodium").unwrap()["id"],
            "new"
        );
        assert_eq!(
            select_version(versions(), Some("old"), "Sodium").unwrap()["id"],
            "old"
        );
    }

    #[test]
    fn rejects_unavailable_explicit_version() {
        let error = select_version(vec![json!({ "id": "new" })], Some("old"), "Sodium")
            .unwrap_err()
            .to_string();
        assert!(error.contains("n’est pas compatible"));
    }

    #[test]
    fn recognizes_installed_and_disabled_versions() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::temporary(directory.path());
        let mods = store.game_dir("instance").join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("sodium.jar.disabled"), b"mod").unwrap();
        let metadata = ContentMetadata {
            project_id: "sodium".into(),
            project_title: "Sodium".into(),
            version_id: "new".into(),
            icon_url: None,
            provider: None,
        };
        std::fs::write(
            mods.join(".sodium.jar.xal.json"),
            serde_json::to_vec(&metadata).unwrap(),
        )
        .unwrap();

        let installed =
            installed_content(&store, "instance", "modrinth", "sodium", Some("new")).unwrap();
        assert_eq!(installed.file_name, "sodium.jar.disabled");
        assert!(!installed.enabled);
        assert!(installed_content(&store, "instance", "modrinth", "sodium", Some("old")).is_none());
        assert!(!mods.join(".sodium.jar.xal.json").exists());
    }

    #[test]
    fn finds_content_when_another_content_folder_is_missing() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::temporary(directory.path());
        let packs = store.game_dir("instance").join("resourcepacks");
        std::fs::create_dir_all(&packs).unwrap();
        std::fs::write(packs.join("pack.zip"), b"pack").unwrap();
        let metadata = ContentMetadata {
            project_id: "pack".into(),
            project_title: "Pack".into(),
            version_id: "v1".into(),
            icon_url: None,
            provider: None,
        };
        std::fs::write(
            packs.join(".pack.zip.xal.json"),
            serde_json::to_vec(&metadata).unwrap(),
        )
        .unwrap();

        assert!(installed_content(&store, "instance", "modrinth", "pack", Some("v1")).is_some());
    }
}
