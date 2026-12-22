use super::{
    api_key, cf_json, cf_post_json, cf_query, install_file, logo_url, numeric_id,
    project_type_from_class, CfFile, CfMod, DownloadUrlResponse, FileResponse, FilesResponse,
    ModResponse, API,
};
use crate::download::{download_file_with_checksum, Checksum};
use crate::error::{AppError, Result};
use crate::models::{Instance, Loader, ProgressEvent};
use crate::modpacks::{pack_relative, safe_relative};
use crate::pack_index::{BlockedMod, BlockedSubstitute, ModpackInstallReport, PackScan};
use crate::providers::substitute::{self, ModrinthFile};
use crate::store::Store;
use crate::transfer::{register_instance, sanitize_name, MAX_ENTRIES, MAX_TOTAL_BYTES};
use chrono::Utc;
use futures_util::{stream, StreamExt, TryStreamExt};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use zip::ZipArchive;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    #[serde(default)]
    manifest_type: String,
    name: Option<String>,
    minecraft: ManifestMinecraft,
    #[serde(default)]
    files: Vec<ManifestFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestMinecraft {
    version: String,
    #[serde(default)]
    mod_loaders: Vec<ManifestLoader>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestLoader {
    id: String,
    #[serde(default)]
    primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestFile {
    #[serde(rename = "projectID")]
    project_id: u64,
    #[serde(rename = "fileID")]
    file_id: u64,
    #[serde(default)]
    required: bool,
}

#[derive(Deserialize)]
struct ModsResponse {
    data: Vec<CfMod>,
}

fn blocked_mod(project_id: u64, name: String, slug: Option<&str>) -> BlockedMod {
    BlockedMod {
        project_id: project_id.to_string(),
        name,
        url: slug.map(|slug| format!("https://www.curseforge.com/minecraft/mc-mods/{slug}")),
        substitute: None,
    }
}

fn blocked_names(blocked: &[BlockedMod]) -> String {
    blocked
        .iter()
        .take(5)
        .map(|mod_entry| mod_entry.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurseforgePackPreflight {
    pub installable: bool,
    pub pack_blocked: bool,
    pub file_count: usize,
    pub blocked: Vec<BlockedMod>,
    pub reason: Option<String>,
}

fn loader_from_manifest(minecraft: &ManifestMinecraft) -> Result<(Loader, Option<String>)> {
    let Some(loader) = minecraft
        .mod_loaders
        .iter()
        .find(|loader| loader.primary)
        .or_else(|| minecraft.mod_loaders.first())
    else {
        return Ok((Loader::Vanilla, None));
    };
    let normalized = loader.id.to_ascii_lowercase();
    let (kind, raw) = if let Some(rest) = normalized.strip_prefix("fabric-loader-") {
        ("fabric", rest)
    } else if let Some(rest) = normalized.strip_prefix("quilt-loader-") {
        ("quilt", rest)
    } else {
        loader.id.split_once('-').ok_or_else(|| {
            AppError::new(format!("Modloader CurseForge invalide : {}", loader.id))
        })?
    };
    let raw = raw.to_string();
    let (kind, version) = if kind.eq_ignore_ascii_case("forge") {
        if raw.starts_with(&format!("{}-", minecraft.version)) {
            (Loader::Forge, raw)
        } else {
            (Loader::Forge, format!("{}-{raw}", minecraft.version))
        }
    } else if kind.eq_ignore_ascii_case("neoforge") {
        (Loader::Neoforge, raw)
    } else if kind.eq_ignore_ascii_case("fabric") {
        (Loader::Fabric, raw)
    } else if kind.eq_ignore_ascii_case("quilt") {
        (Loader::Quilt, raw)
    } else {
        return Err(AppError::new(format!(
            "Modloader CurseForge non pris en charge : {}",
            loader.id
        )));
    };
    Ok((kind, Some(version)))
}

fn read_manifest(archive: &mut ZipArchive<fs::File>, prefix: &str) -> Result<(Manifest, String)> {
    let direct = format!("{prefix}manifest.json");
    let name = if archive.by_name(&direct).is_ok() {
        direct
    } else {
        let mut names = Vec::new();
        for index in 0..archive.len() {
            names.push(archive.by_index(index)?.name()?.to_string());
        }
        names
            .into_iter()
            .filter(|name| name.ends_with("manifest.json"))
            .min_by_key(|name| name.matches('/').count())
            .ok_or_else(|| AppError::new("manifest.json CurseForge introuvable"))?
    };
    let prefix = name
        .strip_suffix("manifest.json")
        .unwrap_or_default()
        .to_string();
    let mut entry = archive
        .by_name(&name)
        .map_err(|_| AppError::new("manifest.json CurseForge introuvable"))?;
    let mut content = String::new();
    entry.read_to_string(&mut content)?;
    let manifest = parse_manifest(&content)?;
    Ok((manifest, prefix))
}

fn extract_overrides(
    archive: &mut ZipArchive<fs::File>,
    prefix: &str,
    game_dir: &std::path::Path,
) -> Result<()> {
    let mut total = 0_u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let Some(path) = entry.enclosed_name() else {
            continue;
        };
        let path_string = path.to_string_lossy().replace('\\', "/");
        let Some(relative) = pack_relative(&path_string, prefix) else {
            continue;
        };
        let target = game_dir.join(safe_relative(relative)?);
        if entry.is_dir() {
            fs::create_dir_all(target)?;
            continue;
        }
        total = total.saturating_add(entry.size());
        if total > MAX_TOTAL_BYTES {
            return Err(AppError::new("Overrides CurseForge trop volumineux"));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = fs::File::create(target)?;
        std::io::copy(&mut entry, &mut output)?;
    }
    Ok(())
}

pub async fn import_archive(
    client: &reqwest::Client,
    store: &Store,
    app: Option<&AppHandle>,
    archive_path: PathBuf,
    custom_name: Option<String>,
    archive_prefix: &str,
    skip_blocked: bool,
) -> Result<(Instance, PackOutcome)> {
    let file = fs::File::open(&archive_path)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|_| AppError::new("Archive CurseForge invalide ou corrompue"))?;
    if archive.len() > MAX_ENTRIES {
        return Err(AppError::new("Cette archive contient trop de fichiers"));
    }
    let (manifest, prefix) = read_manifest(&mut archive, archive_prefix)?;
    let (loader, loader_version) = loader_from_manifest(&manifest.minecraft)?;
    let id = uuid::Uuid::new_v4().to_string();
    let game_dir = store.game_dir(&id);
    fs::create_dir_all(&game_dir)?;
    let result = async {
        extract_overrides(&mut archive, &prefix, &game_dir)?;
        install_pack_files(
            client,
            store,
            app,
            &manifest,
            &store.instance_dir(&id),
            skip_blocked,
        )
        .await
    }
    .await;
    let outcome = match result {
        Ok(outcome) => outcome,
        Err(error) => {
            let _ = fs::remove_dir_all(store.instance_dir(&id));
            return Err(error);
        }
    };
    let name = custom_name
        .filter(|name| !name.trim().is_empty())
        .or_else(|| manifest.name.clone())
        .map(|name| sanitize_name(&name, "Modpack CurseForge"))
        .unwrap_or_else(|| "Modpack CurseForge".into());
    let instance = Instance {
        id,
        name,
        version_id: manifest.minecraft.version.clone(),
        loader,
        loader_version,
        color: "#8b5cf6".into(),
        memory_min: 512,
        memory_max: 4096,
        resolution_width: 1280,
        resolution_height: 720,
        fullscreen: false,
        close_on_launch: false,
        java_path: None,
        java_major: None,
        jvm_arguments: String::new(),
        server_address: None,
        icon_url: None,
        icon_file: None,
        modules: Default::default(),
        graphics_mode: Default::default(),
        created_at: Utc::now(),
        last_played_at: None,
        total_play_seconds: 0,
        perf_profile: None,
        perf_optional: Vec::new(),
        perf_experimental: false,
    };
    fs::write(
        store
            .instance_dir(&instance.id)
            .join("curseforge-manifest.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    register_instance(store, instance).map(|instance| (instance, outcome))
}

async fn bulk_mods(
    client: &reqwest::Client,
    key: &str,
    ids: &[u64],
) -> Result<HashMap<u64, CfMod>> {
    let mut map = HashMap::new();
    for chunk in ids.chunks(50) {
        let response: ModsResponse = cf_post_json(
            client,
            key,
            "/mods",
            &json!({ "modIds": chunk }),
            "Mods du modpack CurseForge",
        )
        .await?;
        for project in response.data {
            map.insert(project.id, project);
        }
    }
    Ok(map)
}

async fn bulk_files(
    client: &reqwest::Client,
    key: &str,
    ids: &[u64],
) -> Result<HashMap<u64, CfFile>> {
    let mut map = HashMap::new();
    for chunk in ids.chunks(50) {
        let response: FilesResponse = cf_post_json(
            client,
            key,
            "/mods/files",
            &json!({ "fileIds": chunk }),
            "Fichiers du modpack CurseForge",
        )
        .await?;
        for file in response.data {
            map.insert(file.id, file);
        }
    }
    Ok(map)
}

struct PackJob {
    project: CfMod,
    file: CfFile,
    project_type: String,
}

/// Fichier requis impossible (ou interdit) à télécharger via l'API CurseForge.
struct BlockedEntry {
    blocked: BlockedMod,
    sha1: Option<String>,
    project_type: String,
    resolved: Option<ModrinthFile>,
}

/// Résultat d'une installation de fichiers de modpack.
pub(crate) struct PackOutcome {
    /// Mods impossibles à télécharger : à récupérer manuellement.
    pub skipped: Vec<BlockedMod>,
    /// Mods bloqués récupérés automatiquement (fichier identique ailleurs).
    pub substituted: Vec<BlockedMod>,
}

fn sha1_of(file: &CfFile) -> Option<String> {
    file.hashes
        .iter()
        .find(|hash| hash.algo == 1)
        .map(|hash| hash.value.trim().to_lowercase())
        .filter(|value| value.len() == 40)
}

fn unique_ids(required: &[&ManifestFile]) -> (Vec<u64>, Vec<u64>) {
    let mut mod_ids = Vec::new();
    let mut file_ids = Vec::new();
    let mut seen_mods = std::collections::HashSet::new();
    let mut seen_files = std::collections::HashSet::new();
    for entry in required {
        if seen_mods.insert(entry.project_id) {
            mod_ids.push(entry.project_id);
        }
        if seen_files.insert(entry.file_id) {
            file_ids.push(entry.file_id);
        }
    }
    (mod_ids, file_ids)
}

fn folder_for_content(project_type: &str) -> Result<&'static str> {
    match project_type {
        "mod" => Ok("mods"),
        "resourcepack" => Ok("resourcepacks"),
        "shader" => Ok("shaderpacks"),
        _ => Err(AppError::new("Type de contenu non pris en charge")),
    }
}

/// Répartit les fichiers requis entre téléchargements CurseForge et mods bloqués.
///
/// Aucun cas n'est fatal : un projet retiré de l'API ou un fichier supprimé
/// devient un mod « bloqué » (récupérable ailleurs ou manuellement) au lieu de
/// faire échouer toute l'installation.
fn split_required(
    required: &[&ManifestFile],
    mods: &HashMap<u64, CfMod>,
    files: &HashMap<u64, CfFile>,
) -> (Vec<PackJob>, Vec<BlockedEntry>) {
    let mut jobs = Vec::new();
    let mut blocked = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in required {
        if !seen.insert((entry.project_id, entry.file_id)) {
            continue;
        }
        let project = mods.get(&entry.project_id);
        let file = files.get(&entry.file_id);
        let name = project
            .map(|project| project.name.clone())
            .unwrap_or_else(|| {
                file.and_then(|file| file.display_name.clone())
                    .filter(|name| !name.trim().is_empty())
                    .map(|name| name.trim().to_string())
                    .unwrap_or_else(|| format!("Projet {}", entry.project_id))
            });
        let project_type = project
            .map(|project| project_type_from_class(project.class_id, "mod"))
            .unwrap_or_else(|| "mod".to_string());
        let allowed = project.is_some_and(|project| project.allow_mod_distribution != Some(false))
            && file.is_some_and(|file| file.is_available);
        match (project, file) {
            (Some(project), Some(file)) if allowed => jobs.push(PackJob {
                project: project.clone(),
                file: file.clone(),
                project_type,
            }),
            _ => blocked.push(BlockedEntry {
                blocked: blocked_mod(
                    entry.project_id,
                    name,
                    project.map(|project| project.slug.as_str()),
                ),
                sha1: file.and_then(sha1_of),
                project_type,
                resolved: None,
            }),
        }
    }
    (jobs, blocked)
}

/// Cherche un fichier binaire identique sur Modrinth (empreinte SHA-1).
/// Un échec réseau n'est pas bloquant : les mods restent simplement manuels.
async fn resolve_substitutes(client: &reqwest::Client, entries: &mut [BlockedEntry]) {
    let hashes: Vec<String> = entries
        .iter()
        .filter_map(|entry| entry.sha1.clone())
        .collect();
    if hashes.is_empty() {
        return;
    }
    let resolved = match substitute::resolve_by_sha1(client, &hashes).await {
        Ok(resolved) => resolved,
        Err(error) => {
            tracing::warn!("Récupération des mods bloqués depuis Modrinth ignorée : {error}");
            return;
        }
    };
    for entry in entries.iter_mut() {
        let Some(sha1) = entry.sha1.as_deref() else {
            continue;
        };
        let Some(file) = resolved.get(sha1) else {
            continue;
        };
        entry.blocked.substitute = Some(BlockedSubstitute {
            provider: "modrinth".into(),
            project_id: file.project_id.clone(),
            version_id: file.version_id.clone(),
            file_name: file.file_name.clone(),
        });
        entry.resolved = Some(file.clone());
    }
}

fn emit_progress(app: Option<&AppHandle>, current: usize, total: usize) {
    let Some(app) = app else {
        return;
    };
    let _ = app.emit(
        "download-progress",
        ProgressEvent {
            operation: "modpack",
            label: "Fichiers du modpack CurseForge",
            current: current as u64,
            total: total as u64,
        },
    );
}

async fn install_pack_files(
    client: &reqwest::Client,
    store: &Store,
    app: Option<&AppHandle>,
    manifest: &Manifest,
    instance_dir: &std::path::Path,
    skip_blocked: bool,
) -> Result<PackOutcome> {
    let required: Vec<&ManifestFile> = manifest.files.iter().filter(|file| file.required).collect();
    if required.is_empty() {
        return Ok(PackOutcome {
            skipped: Vec::new(),
            substituted: Vec::new(),
        });
    }
    let key = api_key()?;
    let (mod_ids, file_ids) = unique_ids(&required);
    let mods = bulk_mods(client, &key, &mod_ids).await?;
    let files = bulk_files(client, &key, &file_ids).await?;
    let (jobs, mut blocked) = split_required(&required, &mods, &files);
    resolve_substitutes(client, &mut blocked).await;
    let (recovered, remaining): (Vec<BlockedEntry>, Vec<BlockedEntry>) = blocked
        .into_iter()
        .partition(|entry| entry.resolved.is_some());
    if !remaining.is_empty() && !skip_blocked {
        let names: Vec<BlockedMod> = remaining
            .iter()
            .map(|entry| entry.blocked.clone())
            .collect();
        return Err(AppError::new(format!(
            "{} mod(s) de ce modpack ne peuvent pas être téléchargés via l’API CurseForge et sont introuvables sur Modrinth ({}) : utilisez « Installer sans ces mods » ou téléchargez-les depuis curseforge.com.",
            remaining.len(),
            blocked_names(&names)
        )));
    }
    let substituted: Vec<BlockedMod> = recovered
        .iter()
        .map(|entry| entry.blocked.clone())
        .collect();
    let total = jobs.len() + recovered.len();
    let concurrency = store.settings()?.download_concurrency.clamp(1, 32);
    let completed = Arc::new(AtomicUsize::new(0));
    emit_progress(app, 0, total);
    stream::iter(jobs.into_iter().map(|job| {
        let app = app.cloned();
        let completed = completed.clone();
        let key = key.clone();
        async move {
            install_file(
                client,
                &key,
                instance_dir,
                &job.project,
                &job.file,
                &job.project_type,
            )
            .await?;
            let current = completed.fetch_add(1, Ordering::Relaxed) + 1;
            emit_progress(app.as_ref(), current, total);
            Ok::<(), AppError>(())
        }
    }))
    .buffer_unordered(concurrency)
    .try_collect::<Vec<()>>()
    .await?;
    let mut recovered_jobs = Vec::new();
    for entry in recovered {
        if let Some(file) = entry.resolved {
            recovered_jobs.push((entry.blocked.name, entry.project_type, file));
        }
    }
    stream::iter(
        recovered_jobs
            .into_iter()
            .map(|(name, project_type, file)| {
                let app = app.cloned();
                let completed = completed.clone();
                async move {
                    substitute::install(
                        client,
                        instance_dir,
                        &name,
                        folder_for_content(&project_type)?,
                        &file,
                    )
                    .await?;
                    let current = completed.fetch_add(1, Ordering::Relaxed) + 1;
                    emit_progress(app.as_ref(), current, total);
                    Ok::<(), AppError>(())
                }
            }),
    )
    .buffer_unordered(concurrency)
    .try_collect::<Vec<()>>()
    .await?;
    Ok(PackOutcome {
        skipped: remaining.into_iter().map(|entry| entry.blocked).collect(),
        substituted,
    })
}

async fn main_pack_file(
    client: &reqwest::Client,
    key: &str,
    project_id: u64,
    project: &CfMod,
) -> Result<CfFile> {
    match project.main_file_id.filter(|id| *id != 0) {
        Some(file_id) => {
            let file: FileResponse = cf_json(
                client,
                key,
                &format!("{API}/mods/{project_id}/files/{file_id}"),
                "Archive du modpack CurseForge",
            )
            .await?;
            Ok(file.data)
        }
        None => {
            let files: FilesResponse = cf_query(
                client,
                key,
                &format!("/mods/{project_id}/files"),
                &[("pageSize", "1".to_string())],
                "Archive du modpack CurseForge",
            )
            .await?;
            files
                .data
                .into_iter()
                .next()
                .ok_or_else(|| AppError::new("Ce modpack n’a aucune archive"))
        }
    }
}

async fn pack_download_url(
    client: &reqwest::Client,
    key: &str,
    project_id: u64,
    file_id: u64,
) -> Result<String> {
    let url: DownloadUrlResponse = cf_json(
        client,
        key,
        &format!("{API}/mods/{project_id}/files/{file_id}/download-url"),
        "URL de téléchargement CurseForge",
    )
    .await?;
    url.data
        .filter(|url| url.starts_with("https://"))
        .ok_or_else(|| {
            AppError::new(
                "Distribution restreinte : l’API CurseForge ne fournit aucune URL pour ce modpack",
            )
        })
}

#[tauri::command]
pub async fn install_curseforge_modpack(
    project_id: String,
    skip_blocked: Option<bool>,
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<ModpackInstallReport> {
    let key = api_key()?;
    let project_id = numeric_id(&project_id, "Identifiant du modpack CurseForge")?;
    let project: ModResponse = cf_json(
        &state.client,
        &key,
        &format!("{API}/mods/{project_id}"),
        "Modpack CurseForge",
    )
    .await?;
    let project = project.data;
    if project_type_from_class(project.class_id, "modpack") != "modpack" {
        return Err(AppError::new("Ce projet n’est pas un modpack"));
    }
    let file = main_pack_file(&state.client, &key, project_id, &project).await?;
    if !file.is_available {
        return Err(AppError::new(
            "L’archive de ce modpack n’est pas disponible",
        ));
    }
    if project.allow_mod_distribution == Some(false) {
        return Err(AppError::new(format!(
            "L’auteur de {} interdit le téléchargement via l’API CurseForge",
            project.name
        )));
    }
    let file_name = file.file_name.as_str();
    if file_name.is_empty() || file_name.contains(['/', '\\']) {
        return Err(AppError::new("Nom d’archive CurseForge dangereux"));
    }
    let url = pack_download_url(&state.client, &key, project_id, file.id).await?;
    let checksum = file
        .hashes
        .iter()
        .find(|hash| hash.algo == 1)
        .map(|hash| Checksum::Sha1(hash.value.clone()))
        .ok_or_else(|| AppError::new("Archive du modpack sans empreinte SHA-1"))?;
    let archive = state.store.root().join("cache").join(file_name);
    download_file_with_checksum(
        &state.client,
        &url,
        &archive,
        Some(&checksum),
        Some(&app),
        "modpack",
        &project.name,
    )
    .await?;
    let (mut instance, outcome) = import_archive(
        &state.client,
        &state.store,
        Some(&app),
        archive,
        None,
        "",
        skip_blocked.unwrap_or(false),
    )
    .await?;
    if let Some(icon) = logo_url(&project) {
        instance.icon_url = Some(icon.clone());
        let mut instances = state.store.instances()?;
        if let Some(stored) = instances.iter_mut().find(|item| item.id == instance.id) {
            stored.icon_url = Some(icon);
        }
        state.store.save_instances(&instances)?;
    }
    Ok(ModpackInstallReport {
        instance,
        skipped: outcome.skipped,
        substituted: outcome.substituted,
    })
}

const MAX_PACK_BYTES: u64 = crate::pack_index::MAX_PACK_BYTES;

fn parse_manifest(content: &str) -> Result<Manifest> {
    let manifest: Manifest = serde_json::from_str(content)
        .map_err(|_| AppError::new("manifest.json CurseForge invalide"))?;
    if !manifest.manifest_type.is_empty() && manifest.manifest_type != "minecraftModpack" {
        return Err(AppError::new("Ce fichier n’est pas un modpack CurseForge"));
    }
    Ok(manifest)
}

fn manifest_project_ids(manifest: &Manifest) -> Vec<String> {
    let mut ids: Vec<String> = manifest
        .files
        .iter()
        .map(|file| file.project_id.to_string())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

fn human_size(bytes: u64) -> String {
    format!("{:.0} Mio", bytes as f64 / 1_048_576.0)
}

const MANIFEST_ENTRY: &str = "manifest.json";

/// Analyse un modpack CurseForge en ne lisant que son `manifest.json`.
///
/// L'API n'expose pas la liste des fichiers d'un modpack : le manifeste est dans
/// l'archive. On le lit donc par requêtes `Range` ([`crate::zip_remote`]) au lieu
/// de télécharger des dizaines ou centaines de Mio, seul repli si le CDN ne
/// gère pas les requêtes partielles.
pub async fn modpack_project_ids(
    client: &reqwest::Client,
    project_id: &str,
    work_dir: &Path,
) -> Result<PackScan> {
    let key = api_key()?;
    let project_id = numeric_id(project_id, "Identifiant du projet CurseForge")?;
    let project: ModResponse = cf_json(
        client,
        &key,
        &format!("{API}/mods/{project_id}"),
        "Projet CurseForge",
    )
    .await?;
    if project.data.allow_mod_distribution == Some(false) {
        return Err(AppError::new(
            "L’auteur de ce modpack interdit le téléchargement via l’API CurseForge",
        ));
    }
    let file = main_pack_file(client, &key, project_id, &project.data).await?;
    if !file.is_available {
        return Err(AppError::new(
            "Le fichier principal de ce modpack n’est plus disponible sur CurseForge",
        ));
    }
    if file.file_length > MAX_PACK_BYTES {
        return Err(AppError::new(format!(
            "Archive du modpack trop volumineuse ({})",
            human_size(file.file_length)
        )));
    }
    let url = pack_download_url(client, &key, project_id, file.id).await?;
    let manifest = fetch_manifest(client, work_dir, project_id, &file, &url).await?;
    Ok(PackScan {
        version_id: file.id.to_string(),
        project_ids: manifest_project_ids(&manifest),
        file_names: Vec::new(),
        blocked_mods: Vec::new(),
        blocked_complete: false,
    })
}

/// Lit le `manifest.json` d'une archive distante sans la télécharger en entier.
async fn fetch_manifest(
    client: &reqwest::Client,
    work_dir: &Path,
    project_id: u64,
    file: &CfFile,
    url: &str,
) -> Result<Manifest> {
    match crate::zip_remote::read_entry(
        client,
        url,
        &[MANIFEST_ENTRY],
        crate::pack_index::MAX_INDEX_BYTES,
    )
    .await
    {
        (_, crate::zip_remote::RemoteOutcome::Found(bytes)) => {
            return parse_manifest(&String::from_utf8_lossy(&bytes));
        }
        (Some(total), crate::zip_remote::RemoteOutcome::TooLarge) => {
            return Err(AppError::new(format!(
                "Manifeste du modpack trop volumineux (archive de {})",
                human_size(total)
            )));
        }
        (_, crate::zip_remote::RemoteOutcome::MissingEntry) => {
            return Err(AppError::new(
                "manifest.json CurseForge introuvable dans l’archive",
            ));
        }
        _ => {
            tracing::debug!(
                "Lecture partielle impossible pour le modpack {project_id} : téléchargement complet"
            );
        }
    }
    let file_name = file.file_name.as_str();
    if file_name.is_empty() || file_name.contains(['/', '\\']) {
        return Err(AppError::new("Nom d’archive CurseForge dangereux"));
    }
    fs::create_dir_all(work_dir)?;
    let archive = work_dir.join(format!("curseforge-{project_id}-{}.zip", file.id));
    download_file_with_checksum(
        client,
        url,
        &archive,
        None,
        None,
        "pack-scan",
        "Analyse du modpack",
    )
    .await?;
    if fs::metadata(&archive)?.len() > MAX_PACK_BYTES {
        let _ = fs::remove_file(&archive);
        return Err(AppError::new(
            "Archive du modpack trop volumineuse pour être analysée",
        ));
    }
    let mut zip = ZipArchive::new(fs::File::open(&archive)?)?;
    let (manifest, _) = read_manifest(&mut zip, "")?;
    drop(zip);
    let _ = fs::remove_file(&archive);
    Ok(manifest)
}

#[tauri::command]
pub async fn inspect_curseforge_modpack(
    project_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<CurseforgePackPreflight> {
    let key = api_key()?;
    let numeric = numeric_id(&project_id, "Identifiant du modpack CurseForge")?;
    let project: ModResponse = cf_json(
        &state.client,
        &key,
        &format!("{API}/mods/{numeric}"),
        "Modpack CurseForge",
    )
    .await?;
    let project = project.data;
    if project_type_from_class(project.class_id, "modpack") != "modpack" {
        return Err(AppError::new("Ce projet n’est pas un modpack"));
    }
    if project.allow_mod_distribution == Some(false) {
        return Ok(CurseforgePackPreflight {
            installable: false,
            pack_blocked: true,
            file_count: 0,
            blocked: Vec::new(),
            reason: Some(format!(
                "L’auteur de {} interdit le téléchargement via l’API CurseForge",
                project.name
            )),
        });
    }
    let file = main_pack_file(&state.client, &key, numeric, &project).await?;
    if !file.is_available {
        return Ok(CurseforgePackPreflight {
            installable: false,
            pack_blocked: false,
            file_count: 0,
            blocked: Vec::new(),
            reason: Some("L’archive de ce modpack n’est pas disponible".into()),
        });
    }
    if let Some(cached) = crate::pack_index::read_cached(&state.store, "curseforge", &project_id) {
        if cached.version_id == file.id.to_string() && cached.blocked_complete {
            return Ok(CurseforgePackPreflight {
                installable: true,
                pack_blocked: false,
                file_count: cached.project_ids.len(),
                blocked: cached.blocked_mods,
                reason: None,
            });
        }
    }
    // Pré-vol réel : on liste les fichiers bloqués une seule fois par version,
    // puis le cache les restitue (30 jours) sans nouvelle requête.
    let work = crate::pack_index::work_dir(&state.store);
    let url = pack_download_url(&state.client, &key, numeric, file.id).await?;
    let manifest = fetch_manifest(&state.client, &work, numeric, &file, &url).await?;
    let project_ids = manifest_project_ids(&manifest);
    let required: Vec<&ManifestFile> = manifest
        .files
        .iter()
        .filter(|entry| entry.required)
        .collect();
    let mut blocked = Vec::new();
    if !required.is_empty() {
        let (mod_ids, file_ids) = unique_ids(&required);
        let mods = bulk_mods(&state.client, &key, &mod_ids).await?;
        let files = bulk_files(&state.client, &key, &file_ids).await?;
        let (_, mut entries) = split_required(&required, &mods, &files);
        resolve_substitutes(&state.client, &mut entries).await;
        blocked = entries.into_iter().map(|entry| entry.blocked).collect();
    }
    let _ = crate::pack_index::write_cached(
        &state.store,
        &crate::pack_index::PackContents {
            provider: "curseforge".into(),
            project_id: project_id.clone(),
            version_id: file.id.to_string(),
            project_ids: project_ids.clone(),
            file_names: Vec::new(),
            unavailable: None,
            unavailable_kind: None,
            blocked_mods: blocked.clone(),
            blocked_complete: true,
            resolved_at: Utc::now().to_rfc3339(),
        },
    );
    Ok(CurseforgePackPreflight {
        installable: true,
        pack_blocked: false,
        file_count: project_ids.len(),
        blocked,
        reason: None,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        loader_from_manifest, split_required, CfFile, CfMod, Manifest, ManifestFile,
        ManifestLoader, ManifestMinecraft,
    };
    use crate::models::Loader;
    use crate::providers::curseforge::CfHash;
    use std::collections::HashMap;

    const SHA1: &str = "4f1c2a1d9b2f7e3c5a6b8d0e1f2a3b4c5d6e7f80";

    fn minecraft(version: &str, loader: Option<&str>) -> ManifestMinecraft {
        ManifestMinecraft {
            version: version.into(),
            mod_loaders: loader
                .map(|id| {
                    vec![ManifestLoader {
                        id: id.into(),
                        primary: true,
                    }]
                })
                .unwrap_or_default(),
        }
    }

    #[test]
    fn maps_curseforge_loaders() {
        let (loader, version) =
            loader_from_manifest(&minecraft("1.20.1", Some("forge-47.2.0"))).unwrap();
        assert_eq!(loader, Loader::Forge);
        assert_eq!(version.as_deref(), Some("1.20.1-47.2.0"));

        let (loader, version) =
            loader_from_manifest(&minecraft("1.21.1", Some("fabric-loader-0.15.11"))).unwrap();
        assert_eq!(loader, Loader::Fabric);
        assert_eq!(version.as_deref(), Some("0.15.11"));

        let (loader, version) =
            loader_from_manifest(&minecraft("1.21.1", Some("neoforge-21.1.77"))).unwrap();
        assert_eq!(loader, Loader::Neoforge);
        assert_eq!(version.as_deref(), Some("21.1.77"));

        assert_eq!(
            loader_from_manifest(&minecraft("1.21.1", None)).unwrap(),
            (Loader::Vanilla, None)
        );
    }

    #[test]
    fn parses_curseforge_manifest() {
        let manifest: Manifest = serde_json::from_str(
            r#"{
                "manifestType": "minecraftModpack",
                "name": "Pack",
                "minecraft": {"version": "1.20.1", "modLoaders": [{"id": "forge-47.2.0", "primary": true}]},
                "files": [
                    {"projectID": 238222, "fileID": 5000, "required": true},
                    {"projectID": 1, "fileID": 2, "required": false}
                ]
            }"#,
        )
        .unwrap();
        assert_eq!(manifest.name.as_deref(), Some("Pack"));
        assert_eq!(manifest.minecraft.version, "1.20.1");
        assert_eq!(manifest.files[0].project_id, 238222);
        assert!(manifest.files[0].required);
        assert!(!manifest.files[1].required);
    }

    fn project(id: u64, allowed: Option<bool>) -> CfMod {
        CfMod {
            id,
            name: format!("Mod {id}"),
            slug: format!("mod-{id}"),
            summary: String::new(),
            authors: Vec::new(),
            logo: None,
            download_count: 0,
            thumbs_up_count: 0,
            class_id: Some(6),
            latest_files_indexes: Vec::new(),
            main_file_id: None,
            allow_mod_distribution: allowed,
        }
    }

    fn file(id: u64, available: bool) -> CfFile {
        CfFile {
            id,
            file_name: format!("mod-{id}.jar"),
            display_name: Some(format!("Mod {id}")),
            release_type: 1,
            file_date: String::new(),
            file_length: 1,
            game_versions: Vec::new(),
            hashes: vec![CfHash {
                value: SHA1.into(),
                algo: 1,
            }],
            dependencies: Vec::new(),
            is_available: available,
        }
    }

    fn required(entries: &[(u64, u64)]) -> Vec<ManifestFile> {
        entries
            .iter()
            .map(|(project_id, file_id)| ManifestFile {
                project_id: *project_id,
                file_id: *file_id,
                required: true,
            })
            .collect()
    }

    #[test]
    fn splits_allowed_blocked_and_deleted_projects() {
        let entries = required(&[(1, 10), (2, 20), (3, 30)]);
        let refs: Vec<&ManifestFile> = entries.iter().collect();
        let mut mods = HashMap::new();
        mods.insert(1, project(1, Some(true)));
        mods.insert(2, project(2, Some(false)));
        let mut files = HashMap::new();
        files.insert(10, file(10, true));
        files.insert(20, file(20, true));
        files.insert(30, file(30, true));

        let (jobs, blocked) = split_required(&refs, &mods, &files);

        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].project.id, 1);
        assert_eq!(jobs[0].project_type, "mod");
        assert_eq!(blocked.len(), 2);
        assert_eq!(blocked[0].blocked.name, "Mod 2");
        assert_eq!(blocked[0].sha1.as_deref(), Some(SHA1));
        assert!(blocked[0].blocked.substitute.is_none());
        assert_eq!(blocked[1].blocked.project_id, "3");
        assert_eq!(blocked[1].sha1.as_deref(), Some(SHA1));
        assert!(blocked[1].blocked.url.is_none());
    }

    #[test]
    fn treats_unavailable_files_as_blocked() {
        let entries = required(&[(1, 10)]);
        let refs: Vec<&ManifestFile> = entries.iter().collect();
        let mut mods = HashMap::new();
        mods.insert(1, project(1, Some(true)));
        let mut files = HashMap::new();
        files.insert(10, file(10, false));

        let (jobs, blocked) = split_required(&refs, &mods, &files);

        assert!(jobs.is_empty());
        assert_eq!(blocked.len(), 1);
        assert_eq!(
            blocked[0].blocked.url.as_deref(),
            Some("https://www.curseforge.com/minecraft/mc-mods/mod-1")
        );
    }
}
