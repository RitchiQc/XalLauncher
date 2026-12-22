use crate::error::{AppError, Result};
use crate::models::{Instance, Loader, ModuleState};
use crate::store::Store;
use crate::transfer::{
    clamp_memory, count_files, curseforge_error, register_instance, sanitize_name, unknown_error,
    valid_color, Format, ImportReport, MAX_ENTRIES, MAX_TOTAL_BYTES,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use zip::ZipArchive;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct XalSettings {
    name: Option<String>,
    color: Option<String>,
    memory_min: Option<u32>,
    memory_max: Option<u32>,
    resolution_width: Option<u32>,
    resolution_height: Option<u32>,
    fullscreen: Option<bool>,
    close_on_launch: Option<bool>,
    java_major: Option<u32>,
    jvm_arguments: Option<String>,
    server_address: Option<String>,
    modules: Option<ModuleState>,
}

#[derive(Debug, Clone, Deserialize)]
struct PrismComponent {
    uid: String,
    version: String,
}

#[derive(Debug, Default, Deserialize)]
struct PrismPack {
    #[serde(default)]
    components: Vec<PrismComponent>,
}

#[derive(Debug, Default, Clone, PartialEq)]
struct PrismConfig {
    name: Option<String>,
    min_memory: Option<u32>,
    max_memory: Option<u32>,
    server_address: Option<String>,
}

fn archive_names(archive: &mut ZipArchive<fs::File>) -> Result<Vec<String>> {
    let mut names = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        names.push(archive.by_index(index)?.name()?.to_string());
    }
    Ok(names)
}

fn find_marker<'a>(names: &'a [String], marker: &str) -> Option<(&'a str, String)> {
    names
        .iter()
        .filter(|name| name.as_str() == marker || name.ends_with(&format!("/{marker}")))
        .min_by_key(|name| name.matches('/').count())
        .map(|name| {
            let prefix = name.strip_suffix(marker).unwrap_or_default().to_string();
            (name.as_str(), prefix)
        })
}

fn read_entry(archive: &mut ZipArchive<fs::File>, name: &str) -> Result<String> {
    let mut file = archive.by_name(name)?;
    let mut content = String::new();
    file.read_to_string(&mut content)?;
    Ok(content)
}

fn detect(archive: &mut ZipArchive<fs::File>) -> Result<(Format, String)> {
    let names = archive_names(archive)?;
    if let Some((_, prefix)) = find_marker(&names, "modrinth.index.json") {
        let format = if find_marker(&names, "xallauncher.json").is_some() {
            Format::XalLauncher
        } else {
            Format::Modrinth
        };
        return Ok((format, prefix));
    }
    if let Some((manifest, prefix)) = find_marker(&names, "manifest.json") {
        if let Ok(content) = read_entry(archive, manifest) {
            if serde_json::from_str::<Value>(&content)
                .map(|value| value["manifestType"] == "minecraftModpack")
                .unwrap_or(false)
            {
                return Ok((Format::CurseForge, prefix));
            }
        }
    }
    if let Some((_, prefix)) = find_marker(&names, "mmc-pack.json") {
        return Ok((Format::Prism, prefix));
    }
    if names
        .iter()
        .any(|name| name == "bin/modpack.jar" || name.ends_with("/bin/modpack.jar"))
    {
        return Ok((Format::Technic, String::new()));
    }
    if let Some((_, prefix)) = find_marker(&names, "xallauncher.json") {
        return Ok((Format::XalLauncher, prefix));
    }
    Ok((Format::Unknown, String::new()))
}

fn read_xal_settings(archive: &mut ZipArchive<fs::File>, prefix: &str) -> Option<XalSettings> {
    let mut candidates = vec!["xallauncher.json".to_string()];
    if !prefix.is_empty() {
        candidates.push(format!("{prefix}xallauncher.json"));
    }
    candidates.into_iter().find_map(|name| {
        read_entry(archive, &name)
            .ok()
            .and_then(|content| serde_json::from_str(&content).ok())
    })
}

fn apply_settings(store: &Store, instance: &mut Instance, settings: &XalSettings) -> Result<()> {
    if let Some(color) = settings.color.as_deref().filter(|value| valid_color(value)) {
        instance.color = color.to_string();
    }
    if settings.memory_min.is_some() || settings.memory_max.is_some() {
        let (min, max) = clamp_memory(
            settings.memory_min.unwrap_or(instance.memory_min),
            settings.memory_max.unwrap_or(instance.memory_max),
        );
        instance.memory_min = min;
        instance.memory_max = max;
    }
    if let (Some(width), Some(height)) = (settings.resolution_width, settings.resolution_height) {
        instance.resolution_width = width.max(640);
        instance.resolution_height = height.max(360);
    }
    if let Some(value) = settings.fullscreen {
        instance.fullscreen = value;
    }
    if let Some(value) = settings.close_on_launch {
        instance.close_on_launch = value;
    }
    if let Some(major) = settings
        .java_major
        .filter(|major| crate::instances::valid_java_major(*major))
    {
        instance.java_major = Some(major);
    }
    if let Some(value) = settings.jvm_arguments.as_deref() {
        if value.len() <= 4096 && !value.chars().any(char::is_control) {
            instance.jvm_arguments = value.trim().to_string();
        }
    }
    if let Some(value) = settings.server_address.as_deref() {
        let value = value.trim();
        instance.server_address =
            if value.is_empty() || value.chars().any(char::is_control) || value.len() > 255 {
                None
            } else {
                Some(value.to_string())
            };
    }
    if let Some(modules) = &settings.modules {
        instance.modules = modules.clone();
    }
    let mut instances = store.instances()?;
    if let Some(existing) = instances.iter_mut().find(|item| item.id == instance.id) {
        *existing = instance.clone();
    } else {
        instances.push(instance.clone());
    }
    store.save_instances(&instances)?;
    Ok(())
}

#[tauri::command]
pub async fn import_instance(
    path: PathBuf,
    name: Option<String>,
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<ImportReport> {
    if !path.is_file() {
        return Err(AppError::new("L’archive à importer est introuvable"));
    }
    let (format, prefix, settings) = {
        let file = fs::File::open(&path)?;
        let mut archive =
            ZipArchive::new(file).map_err(|_| AppError::new("Fichier ZIP invalide ou corrompu"))?;
        if archive.len() > MAX_ENTRIES {
            return Err(AppError::new("Cette archive contient trop de fichiers"));
        }
        let (format, prefix) = detect(&mut archive)?;
        let settings = matches!(format, Format::Modrinth | Format::XalLauncher)
            .then(|| read_xal_settings(&mut archive, &prefix))
            .flatten();
        (format, prefix, settings)
    };
    match format {
        Format::Modrinth | Format::XalLauncher => {
            let custom_name = name
                .filter(|value| !value.trim().is_empty())
                .or_else(|| settings.as_ref().and_then(|value| value.name.clone()))
                .map(|value| sanitize_name(&value, "Instance importée"));
            let mut instance = crate::modpacks::import_pack(
                state.client.clone(),
                state.store.clone(),
                Some(app),
                path,
                custom_name,
                &prefix,
            )
            .await?;
            if let Some(settings) = &settings {
                apply_settings(&state.store, &mut instance, settings)?;
            }
            let imported_files = count_files(&state.store.game_dir(&instance.id));
            Ok(ImportReport {
                instance,
                format: if settings.is_some() || format == Format::XalLauncher {
                    "XalLauncher"
                } else {
                    "Modrinth"
                }
                .into(),
                imported_files,
                warnings: Vec::new(),
            })
        }
        Format::Prism => {
            let store = state.store.clone();
            tokio::task::spawn_blocking(move || import_prism_archive(&store, &path, &prefix, name))
                .await
                .map_err(|error| AppError::new(error.to_string()))?
        }
        Format::CurseForge => {
            let (imported, outcome) = crate::providers::curseforge::pack::import_archive(
                &state.client,
                &state.store,
                Some(&app),
                path,
                name,
                &prefix,
                true,
            )
            .await?;
            let imported_files = count_files(&state.store.game_dir(&imported.id));
            let mut warnings = Vec::new();
            if !outcome.substituted.is_empty() {
                warnings.push(format!(
                    "{} mod(s) bloqué(s) sur CurseForge ont été récupérés depuis Modrinth (même fichier).",
                    outcome.substituted.len()
                ));
            }
            if !outcome.skipped.is_empty() {
                warnings.push(format!(
                    "{} mod(s) ignoré(s) : l’auteur interdit le téléchargement via l’API CurseForge et le fichier est introuvable sur Modrinth ({}). Ajoutez-les manuellement depuis curseforge.com.",
                    outcome.skipped.len(),
                    outcome
                        .skipped
                        .iter()
                        .take(5)
                        .map(|item| item.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            Ok(ImportReport {
                instance: imported,
                format: "CurseForge".into(),
                imported_files,
                warnings,
            })
        }
        Format::Technic => Err(AppError::new(
            "Les packs Technic ne sont pas pris en charge : importez le dossier .minecraft de l’instance ou un export Modrinth/CurseForge.",
        )),
        Format::Unknown => Err(unknown_error()),
    }
}

#[tauri::command]
pub async fn import_instance_folder(
    path: PathBuf,
    name: Option<String>,
    state: tauri::State<'_, crate::AppState>,
) -> Result<ImportReport> {
    if !path.is_dir() {
        return Err(AppError::new("Le dossier à importer est introuvable"));
    }
    let format = detect_folder_format(&path);
    let store = state.store.clone();
    tokio::task::spawn_blocking(move || match format {
        FolderFormat::Prism => import_prism_folder(&store, &path, name),
        FolderFormat::AtLauncher => import_atlauncher_folder(&store, &path, name),
        FolderFormat::Ftb => import_ftb_folder(&store, &path, name),
        FolderFormat::Minecraft => import_minecraft_folder(&store, &path, name),
        FolderFormat::Unknown => Err(AppError::new(
            "Dossier non reconnu : aucun marqueur Prism (mmc-pack.json), ATLauncher (instance.json), FTB App ni .minecraft (launcher_profiles.json / versions).",
        )),
    })
    .await
    .map_err(|error| AppError::new(error.to_string()))?
}

fn import_prism_archive(
    store: &Store,
    path: &Path,
    prefix: &str,
    custom_name: Option<String>,
) -> Result<ImportReport> {
    let file = fs::File::open(path)?;
    let mut archive =
        ZipArchive::new(file).map_err(|_| AppError::new("Fichier ZIP invalide ou corrompu"))?;
    if archive.len() > MAX_ENTRIES {
        return Err(AppError::new("Cette archive contient trop de fichiers"));
    }
    let pack_content =
        read_entry(&mut archive, &format!("{prefix}mmc-pack.json")).map_err(|_| {
            AppError::new(
                "mmc-pack.json introuvable : cette archive n’est pas une instance Prism/MultiMC",
            )
        })?;
    let pack: PrismPack =
        serde_json::from_str(&pack_content).map_err(|_| AppError::new("mmc-pack.json invalide"))?;
    let (version_id, loader, loader_version) = prism_target(&pack.components)?;
    let config = read_entry(&mut archive, &format!("{prefix}instance.cfg"))
        .map(|content| parse_instance_cfg(&content))
        .unwrap_or_default();
    let name = custom_name
        .filter(|value| !value.trim().is_empty())
        .or_else(|| config.name.clone())
        .unwrap_or_else(|| {
            path.file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or("Instance importée")
                .to_string()
        });
    let instance = build_instance(name, version_id, loader, loader_version, config);
    let game_dir = store.game_dir(&instance.id);
    fs::create_dir_all(&game_dir)?;
    let game_prefix = prism_game_prefix(&mut archive, prefix);
    let root_layout = game_prefix == prefix;
    let imported_files =
        match extract_prism_archive(&mut archive, &game_prefix, root_layout, &game_dir) {
            Ok(files) => files,
            Err(error) => {
                let _ = fs::remove_dir_all(store.instance_dir(&instance.id));
                return Err(error);
            }
        };
    let instance = register_instance(store, instance)?;
    let mut warnings = Vec::new();
    if imported_files == 0 {
        warnings.push("Aucun fichier de jeu n’a été trouvé dans l’archive".to_string());
    }
    Ok(ImportReport {
        instance,
        format: "Prism / MultiMC".into(),
        imported_files,
        warnings,
    })
}

fn prism_game_prefix(archive: &mut ZipArchive<fs::File>, prefix: &str) -> String {
    for candidate in [
        format!("{prefix}.minecraft/"),
        format!("{prefix}minecraft/"),
    ] {
        for index in 0..archive.len() {
            if let Ok(entry) = archive.by_index(index) {
                if entry
                    .name()
                    .map(|name| name.starts_with(&candidate))
                    .unwrap_or(false)
                {
                    return candidate;
                }
            }
        }
    }
    prefix.to_string()
}

fn extract_prism_archive(
    archive: &mut ZipArchive<fs::File>,
    game_prefix: &str,
    root_layout: bool,
    game_dir: &Path,
) -> Result<u64> {
    let mut imported = 0_u64;
    let mut total = 0_u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        if entry.is_symlink() || entry.is_dir() {
            continue;
        }
        let Some(entry_path) = entry.enclosed_name() else {
            continue;
        };
        let entry_name = entry_path.to_string_lossy().replace('\\', "/");
        let Some(relative) = entry_name.strip_prefix(game_prefix) else {
            continue;
        };
        if relative.is_empty() || should_skip_entry(relative, root_layout) {
            continue;
        }
        total = total.saturating_add(entry.size());
        if total > MAX_TOTAL_BYTES {
            return Err(AppError::new(
                "Cette instance dépasse la taille maximale autorisée (32 Go)",
            ));
        }
        let target = game_dir.join(crate::modpacks::safe_relative(relative)?);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = fs::File::create(target)?;
        std::io::copy(&mut entry, &mut output)?;
        imported += 1;
    }
    Ok(imported)
}

fn should_skip_entry(relative: &str, root_layout: bool) -> bool {
    let first = relative.split('/').next().unwrap_or("");
    if matches!(
        first,
        "logs"
            | "crash-reports"
            | "usercache.json"
            | "launcher_profiles.json"
            | "launcher_accounts.json"
            | "launcher_log.txt"
    ) {
        return true;
    }
    if relative.ends_with(".part")
        || relative.ends_with(".xal-tmp")
        || relative.ends_with(".xal-backup")
        || relative.ends_with(".xal.json")
    {
        return true;
    }
    root_layout
        && matches!(
            first,
            "instance.cfg" | "mmc-pack.json" | "patches" | "icons" | "jarmods" | "natives"
        )
}

fn import_prism_folder(
    store: &Store,
    path: &Path,
    custom_name: Option<String>,
) -> Result<ImportReport> {
    if path.join("manifest.json").is_file() {
        let content = fs::read_to_string(path.join("manifest.json")).unwrap_or_default();
        if serde_json::from_str::<Value>(&content)
            .map(|value| value["manifestType"] == "minecraftModpack")
            .unwrap_or(false)
        {
            return Err(curseforge_error());
        }
    }
    let pack_path = path.join("mmc-pack.json");
    if !pack_path.is_file() {
        return Err(AppError::new(
            "Dossier Prism/MultiMC non reconnu : mmc-pack.json est absent. \
             Sélectionnez le dossier de l’instance, pas le dossier .minecraft.",
        ));
    }
    let pack: PrismPack = serde_json::from_str(&fs::read_to_string(&pack_path)?)
        .map_err(|_| AppError::new("mmc-pack.json invalide"))?;
    let (version_id, loader, loader_version) = prism_target(&pack.components)?;
    let config = fs::read_to_string(path.join("instance.cfg"))
        .map(|content| parse_instance_cfg(&content))
        .unwrap_or_default();
    let name = custom_name
        .filter(|value| !value.trim().is_empty())
        .or_else(|| config.name.clone())
        .unwrap_or_else(|| {
            path.file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("Instance importée")
                .to_string()
        });
    let instance = build_instance(name, version_id, loader, loader_version, config);
    let (game_root, root_layout) = if path.join(".minecraft").is_dir() {
        (path.join(".minecraft"), false)
    } else if path.join("minecraft").is_dir() {
        (path.join("minecraft"), false)
    } else {
        (path.to_path_buf(), true)
    };
    let game_dir = store.game_dir(&instance.id);
    fs::create_dir_all(&game_dir)?;
    let mut imported_files = 0_u64;
    let mut total_bytes = 0_u64;
    let result = copy_folder_files(
        &game_root,
        &game_root,
        &game_dir,
        root_layout,
        &mut imported_files,
        &mut total_bytes,
    );
    if let Err(error) = result {
        let _ = fs::remove_dir_all(store.instance_dir(&instance.id));
        return Err(error);
    }
    let instance = register_instance(store, instance)?;
    let mut warnings = Vec::new();
    if imported_files == 0 {
        warnings.push("Aucun fichier de jeu n’a été trouvé dans le dossier".to_string());
    }
    Ok(ImportReport {
        instance,
        format: "Prism / MultiMC".into(),
        imported_files,
        warnings,
    })
}

fn copy_folder_files(
    source_root: &Path,
    current: &Path,
    destination: &Path,
    root_layout: bool,
    imported_files: &mut u64,
    total_bytes: &mut u64,
) -> Result<()> {
    for entry in fs::read_dir(current)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let relative_path = entry
            .path()
            .strip_prefix(source_root)
            .map_err(|_| AppError::new("Chemin d’import invalide"))?
            .to_path_buf();
        let relative = relative_path.to_string_lossy().replace('\\', "/");
        if should_skip_entry(&relative, root_layout) {
            continue;
        }
        if file_type.is_dir() {
            copy_folder_files(
                source_root,
                &entry.path(),
                destination,
                root_layout,
                imported_files,
                total_bytes,
            )?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let size = entry.metadata()?.len();
        *total_bytes = total_bytes.saturating_add(size);
        if *total_bytes > MAX_TOTAL_BYTES {
            return Err(AppError::new(
                "Cette instance dépasse la taille maximale autorisée (32 Go)",
            ));
        }
        let target = destination.join(&relative_path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(entry.path(), target)?;
        *imported_files += 1;
    }
    Ok(())
}

fn prism_target(components: &[PrismComponent]) -> Result<(String, Loader, Option<String>)> {
    let minecraft = components
        .iter()
        .find(|component| component.uid == "net.minecraft")
        .map(|component| component.version.trim().to_string())
        .filter(|value| crate::instances::valid_version(value))
        .ok_or_else(|| AppError::new("Version Minecraft absente ou invalide dans mmc-pack.json"))?;
    for (uid, loader) in [
        ("net.fabricmc.fabric-loader", Loader::Fabric),
        ("org.quiltmc.quilt-loader", Loader::Quilt),
        ("net.minecraftforge", Loader::Forge),
        ("net.neoforged", Loader::Neoforge),
    ] {
        if let Some(component) = components.iter().find(|component| component.uid == uid) {
            let mut version = component.version.trim().to_string();
            if loader == Loader::Forge && !version.starts_with(&format!("{minecraft}-")) {
                version = format!("{minecraft}-{version}");
            }
            if !crate::instances::valid_version(&version) {
                return Err(AppError::new(
                    "Version du modloader invalide dans mmc-pack.json",
                ));
            }
            return Ok((minecraft, loader, Some(version)));
        }
    }
    Ok((minecraft, Loader::Vanilla, None))
}

fn parse_instance_cfg(content: &str) -> PrismConfig {
    let mut config = PrismConfig::default();
    for line in content.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "name" if !value.is_empty() => config.name = Some(value.to_string()),
            "MinMemAlloc" => config.min_memory = value.parse().ok(),
            "MaxMemAlloc" => config.max_memory = value.parse().ok(),
            "JoinServerOnLaunchAddress" if !value.is_empty() => {
                config.server_address = Some(value.to_string());
            }
            _ => {}
        }
    }
    config
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AtLauncherLoaderInfo {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    version: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AtLauncherLauncherInfo {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    loader_version: Option<AtLauncherLoaderInfo>,
}

#[derive(Debug, Deserialize)]
struct AtLauncherInstanceFile {
    id: String,
    #[serde(default)]
    launcher: Option<AtLauncherLauncherInfo>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FtbInstanceFile {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    min_memory: Option<u32>,
    #[serde(default)]
    max_memory: Option<u32>,
}

#[derive(Debug, PartialEq, Eq)]
enum FolderFormat {
    Prism,
    AtLauncher,
    Ftb,
    Minecraft,
    Unknown,
}

fn detect_folder_format(path: &Path) -> FolderFormat {
    if path.join("mmc-pack.json").is_file() {
        return FolderFormat::Prism;
    }
    if let Ok(content) = fs::read_to_string(path.join("instance.json")) {
        if let Ok(value) = serde_json::from_str::<Value>(&content) {
            if value
                .get("launcher")
                .is_some_and(|launcher| launcher.is_object())
            {
                return FolderFormat::AtLauncher;
            }
            if value.get("packID").is_some() || value.get("versionID").is_some() {
                return FolderFormat::Ftb;
            }
        }
    }
    if path.join("launcher_profiles.json").is_file() || path.join("versions").is_dir() {
        return FolderFormat::Minecraft;
    }
    FolderFormat::Unknown
}

fn folder_name(path: &Path) -> String {
    path.file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("Instance importée")
        .to_string()
}

fn empty_warning(imported: u64) -> Vec<String> {
    if imported == 0 {
        vec!["Aucun fichier de jeu n’a été trouvé dans le dossier".to_string()]
    } else {
        Vec::new()
    }
}

fn loader_from_label(label: &str) -> Option<Loader> {
    match label.trim().to_ascii_lowercase().as_str() {
        "forge" => Some(Loader::Forge),
        "neoforge" => Some(Loader::Neoforge),
        "fabric" => Some(Loader::Fabric),
        "quilt" => Some(Loader::Quilt),
        _ => None,
    }
}

/// Forge attend `1.20.1-47.2.0`, NeoForge `21.1.72` : normalise sans dupliquer le préfixe.
fn loader_version_for(loader: Loader, minecraft: &str, raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let value = match loader {
        Loader::Forge => {
            if raw.starts_with(&format!("{minecraft}-")) {
                raw.to_string()
            } else {
                format!("{minecraft}-{raw}")
            }
        }
        Loader::Neoforge => raw
            .strip_prefix(&format!("{minecraft}-"))
            .unwrap_or(raw)
            .to_string(),
        _ => raw.to_string(),
    };
    crate::instances::valid_version(&value).then_some(value)
}

/// Ligne de journal Minecraft : `Loading Minecraft 1.20.1 with Fabric Loader 0.15.0`.
fn parse_loading_line(log: &str) -> Option<(String, Loader, Option<String>)> {
    for line in log.lines() {
        let Some(index) = line.find("Loading Minecraft ") else {
            continue;
        };
        let rest = &line[index + "Loading Minecraft ".len()..];
        let minecraft = rest.split_whitespace().next()?.trim().to_string();
        if !crate::instances::valid_version(&minecraft) {
            continue;
        }
        let remain = rest[minecraft.len()..].trim();
        let Some(loader_part) = remain.strip_prefix("with ") else {
            return Some((minecraft, Loader::Vanilla, None));
        };
        let words: Vec<&str> = loader_part.split_whitespace().collect();
        let (Some(label), Some(raw)) = (words.first(), words.last()) else {
            continue;
        };
        if let Some(loader) = loader_from_label(label) {
            return Some((
                minecraft.clone(),
                loader,
                loader_version_for(loader, &minecraft, raw),
            ));
        }
        return Some((minecraft, Loader::Vanilla, None));
    }
    None
}

fn resolve_minecraft_profile(path: &Path, id: &str) -> Option<(String, Loader, Option<String>)> {
    let version_json =
        fs::read_to_string(path.join("versions").join(id).join(format!("{id}.json")))
            .ok()
            .and_then(|content| serde_json::from_str::<Value>(&content).ok());
    let minecraft = version_json
        .as_ref()
        .and_then(|value| value["inheritsFrom"].as_str())
        .map(str::to_string)
        .unwrap_or_else(|| id.to_string());
    if !crate::instances::valid_version(&minecraft) {
        return None;
    }
    let lower = id.to_ascii_lowercase();
    let loader = if lower.contains("fabric-loader") {
        Loader::Fabric
    } else if lower.contains("quilt-loader") {
        Loader::Quilt
    } else if lower.contains("neoforge") {
        Loader::Neoforge
    } else if lower.contains("forge") {
        Loader::Forge
    } else {
        Loader::Vanilla
    };
    if loader == Loader::Vanilla {
        return Some((minecraft, Loader::Vanilla, None));
    }
    let raw = match loader {
        Loader::Fabric => id.strip_prefix("fabric-loader-"),
        Loader::Quilt => id.strip_prefix("quilt-loader-"),
        Loader::Forge => id.strip_prefix(&format!("{minecraft}-forge-")),
        Loader::Neoforge => id.strip_prefix("neoforge-"),
        Loader::Vanilla | Loader::Horizon => None,
    }?;
    let raw = raw.strip_suffix(&format!("-{minecraft}")).unwrap_or(raw);
    let version = loader_version_for(loader, &minecraft, raw)?;
    Some((minecraft, loader, Some(version)))
}

fn version_rank(id: &str) -> Vec<u64> {
    id.split(|character: char| !character.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u64>().ok())
        .collect()
}

fn minecraft_target(path: &Path) -> Result<(String, Loader, Option<String>)> {
    let mut candidates: Vec<String> = Vec::new();
    if let Ok(content) = fs::read_to_string(path.join("launcher_profiles.json")) {
        if let Ok(value) = serde_json::from_str::<Value>(&content) {
            let mut entries: Vec<(&String, &Value)> = value["profiles"]
                .as_object()
                .into_iter()
                .flatten()
                .collect();
            entries.sort_by(|left, right| {
                right.1["lastUsed"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(left.1["lastUsed"].as_str().unwrap_or(""))
            });
            for (_, profile) in entries {
                if let Some(id) = profile["lastVersionId"].as_str() {
                    candidates.push(id.to_string());
                }
            }
        }
    }
    if candidates.is_empty() {
        if let Ok(entries) = fs::read_dir(path.join("versions")) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    candidates.push(entry.file_name().to_string_lossy().to_string());
                }
            }
            // Ordre déterministe : version la plus récente d'abord (comparaison numérique).
            candidates.sort_by(|left, right| {
                version_rank(right)
                    .cmp(&version_rank(left))
                    .then_with(|| right.cmp(left))
            });
        }
    }
    candidates
        .iter()
        .find_map(|id| resolve_minecraft_profile(path, id))
        .ok_or_else(|| {
            AppError::new(
                "Version Minecraft introuvable : le dossier ne contient ni launcher_profiles.json ni versions/.",
            )
        })
}

fn ftb_target(path: &Path) -> Result<(String, Loader, Option<String>)> {
    for log in ["latest.log", "debug.log"] {
        if let Ok(content) = fs::read_to_string(path.join("logs").join(log)) {
            if let Some(target) = parse_loading_line(&content) {
                return Ok(target);
            }
        }
    }
    Err(AppError::new(
        "Version Minecraft introuvable : lancez le pack une fois dans FTB App pour générer logs/latest.log, puis réimportez le dossier.",
    ))
}

fn copy_file_with_cap(
    source: &Path,
    target: &Path,
    imported: &mut u64,
    total: &mut u64,
) -> Result<()> {
    let size = fs::metadata(source)?.len();
    *total = total.saturating_add(size);
    if *total > MAX_TOTAL_BYTES {
        return Err(AppError::new(
            "Cette instance dépasse la taille maximale autorisée (32 Go)",
        ));
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, target)?;
    *imported += 1;
    Ok(())
}

fn copy_tree(source: &Path, destination: &Path, imported: &mut u64, total: &mut u64) -> Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            copy_tree(
                &entry.path(),
                &destination.join(entry.file_name()),
                imported,
                total,
            )?;
        } else if file_type.is_file() {
            copy_file_with_cap(
                &entry.path(),
                &destination.join(entry.file_name()),
                imported,
                total,
            )?;
        }
    }
    Ok(())
}

const IMPORTED_CONTENT: [&str; 8] = [
    "mods",
    "config",
    "resourcepacks",
    "shaderpacks",
    "saves",
    "defaultconfigs",
    "kubejs",
    "scripts",
];

/// Copie uniquement le contenu de jeu (jamais `versions/`, `libraries/`, caches ou sauvegardes du launcher).
fn copy_game_content(
    source_root: &Path,
    destination: &Path,
    imported: &mut u64,
    total: &mut u64,
) -> Result<()> {
    for folder in IMPORTED_CONTENT {
        let from = source_root.join(folder);
        if from.is_dir() {
            copy_tree(&from, &destination.join(folder), imported, total)?;
        }
    }
    for file in ["options.txt", "servers.dat"] {
        let from = source_root.join(file);
        if from.is_file() {
            copy_file_with_cap(&from, &destination.join(file), imported, total)?;
        }
    }
    Ok(())
}

fn import_atlauncher_folder(
    store: &Store,
    path: &Path,
    custom_name: Option<String>,
) -> Result<ImportReport> {
    let content = fs::read_to_string(path.join("instance.json"))?;
    let file: AtLauncherInstanceFile = serde_json::from_str(&content)
        .map_err(|_| AppError::new("instance.json ATLauncher invalide"))?;
    let version_id = file.id.trim().to_string();
    if !crate::instances::valid_version(&version_id) {
        return Err(AppError::new(
            "Version Minecraft invalide dans instance.json ATLauncher",
        ));
    }
    let launcher = file.launcher.unwrap_or_default();
    let (loader, loader_version) = launcher
        .loader_version
        .as_ref()
        .and_then(|info| {
            loader_from_label(&info.kind).map(|loader| {
                let version = info
                    .version
                    .as_deref()
                    .and_then(|raw| loader_version_for(loader, &version_id, raw));
                (loader, version)
            })
        })
        .unwrap_or((Loader::Vanilla, None));
    let name = custom_name
        .filter(|value| !value.trim().is_empty())
        .or(launcher.name)
        .unwrap_or_else(|| folder_name(path));
    let instance = build_instance(
        name,
        version_id,
        loader,
        loader_version,
        PrismConfig::default(),
    );
    let game_dir = store.game_dir(&instance.id);
    fs::create_dir_all(&game_dir)?;
    let (mut imported, mut total) = (0_u64, 0_u64);
    if let Err(error) = copy_game_content(path, &game_dir, &mut imported, &mut total) {
        let _ = fs::remove_dir_all(store.instance_dir(&instance.id));
        return Err(error);
    }
    let instance = register_instance(store, instance)?;
    Ok(ImportReport {
        instance,
        format: "ATLauncher".into(),
        imported_files: imported,
        warnings: empty_warning(imported),
    })
}

fn import_ftb_folder(
    store: &Store,
    path: &Path,
    custom_name: Option<String>,
) -> Result<ImportReport> {
    let info: FtbInstanceFile = fs::read_to_string(path.join("instance.json"))
        .ok()
        .and_then(|content| serde_json::from_str(&content).ok())
        .unwrap_or_default();
    let (version_id, loader, loader_version) = ftb_target(path)?;
    let name = custom_name
        .filter(|value| !value.trim().is_empty())
        .or(info.name)
        .unwrap_or_else(|| folder_name(path));
    let config = PrismConfig {
        min_memory: info.min_memory,
        max_memory: info.max_memory,
        ..PrismConfig::default()
    };
    let instance = build_instance(name, version_id, loader, loader_version, config);
    let game_dir = store.game_dir(&instance.id);
    fs::create_dir_all(&game_dir)?;
    let (mut imported, mut total) = (0_u64, 0_u64);
    if let Err(error) = copy_game_content(path, &game_dir, &mut imported, &mut total) {
        let _ = fs::remove_dir_all(store.instance_dir(&instance.id));
        return Err(error);
    }
    let instance = register_instance(store, instance)?;
    Ok(ImportReport {
        instance,
        format: "FTB App".into(),
        imported_files: imported,
        warnings: empty_warning(imported),
    })
}

fn import_minecraft_folder(
    store: &Store,
    path: &Path,
    custom_name: Option<String>,
) -> Result<ImportReport> {
    let (version_id, loader, loader_version) = minecraft_target(path)?;
    let name = custom_name
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| folder_name(path));
    let instance = build_instance(
        name,
        version_id,
        loader,
        loader_version,
        PrismConfig::default(),
    );
    let game_dir = store.game_dir(&instance.id);
    fs::create_dir_all(&game_dir)?;
    let (mut imported, mut total) = (0_u64, 0_u64);
    if let Err(error) = copy_game_content(path, &game_dir, &mut imported, &mut total) {
        let _ = fs::remove_dir_all(store.instance_dir(&instance.id));
        return Err(error);
    }
    let instance = register_instance(store, instance)?;
    Ok(ImportReport {
        instance,
        format: "Minecraft".into(),
        imported_files: imported,
        warnings: empty_warning(imported),
    })
}

fn build_instance(
    name: String,
    version_id: String,
    loader: Loader,
    loader_version: Option<String>,
    config: PrismConfig,
) -> Instance {
    let (memory_min, memory_max) = clamp_memory(
        config.min_memory.unwrap_or(512),
        config.max_memory.unwrap_or(4096),
    );
    Instance {
        id: uuid::Uuid::new_v4().to_string(),
        name: sanitize_name(&name, "Instance importée"),
        version_id,
        loader,
        loader_version,
        color: "#8b5cf6".into(),
        memory_min,
        memory_max,
        resolution_width: 1280,
        resolution_height: 720,
        fullscreen: false,
        close_on_launch: false,
        java_path: None,
        java_major: None,
        jvm_arguments: String::new(),
        server_address: config.server_address.filter(|value| {
            !value.is_empty() && value.len() <= 255 && !value.chars().any(char::is_control)
        }),
        icon_url: None,
        icon_file: None,
        modules: ModuleState::default(),
        graphics_mode: Default::default(),
        created_at: Utc::now(),
        last_played_at: None,
        total_play_seconds: 0,
        perf_profile: None,
        perf_optional: Vec::new(),
        perf_experimental: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_zip(path: &Path, entries: &[(&str, &str)]) {
        let file = fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        for (name, content) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    fn format_of(path: &Path) -> Format {
        let file = fs::File::open(path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        detect(&mut archive).unwrap().0
    }

    #[test]
    fn detects_supported_formats() {
        let directory = tempfile::tempdir().unwrap();
        let modrinth = directory.path().join("pack.mrpack");
        write_zip(&modrinth, &[("modrinth.index.json", "{}")]);
        assert_eq!(format_of(&modrinth), Format::Modrinth);

        let curseforge = directory.path().join("curseforge.zip");
        write_zip(
            &curseforge,
            &[("manifest.json", "{\"manifestType\":\"minecraftModpack\"}")],
        );
        assert_eq!(format_of(&curseforge), Format::CurseForge);

        let prism = directory.path().join("prism.zip");
        write_zip(&prism, &[("mmc-pack.json", "{\"components\":[]}")]);
        assert_eq!(format_of(&prism), Format::Prism);

        let nested = directory.path().join("nested.zip");
        write_zip(&nested, &[("MonPack/mmc-pack.json", "{\"components\":[]}")]);
        assert_eq!(format_of(&nested), Format::Prism);
    }

    #[test]
    fn maps_prism_components() {
        let forge = vec![
            PrismComponent {
                uid: "net.minecraft".into(),
                version: "1.20.1".into(),
            },
            PrismComponent {
                uid: "net.minecraftforge".into(),
                version: "47.2.0".into(),
            },
        ];
        let (minecraft, loader, version) = prism_target(&forge).unwrap();
        assert_eq!(minecraft, "1.20.1");
        assert_eq!(loader, Loader::Forge);
        assert_eq!(version.as_deref(), Some("1.20.1-47.2.0"));

        let vanilla = vec![PrismComponent {
            uid: "net.minecraft".into(),
            version: "1.21.1".into(),
        }];
        let (_, loader, version) = prism_target(&vanilla).unwrap();
        assert_eq!(loader, Loader::Vanilla);
        assert!(version.is_none());
    }

    #[test]
    fn parses_instance_cfg() {
        let config = parse_instance_cfg(
            "[General]\nname=Mon pack\nMaxMemAlloc=6144\nMinMemAlloc=1024\n\
             JoinServerOnLaunchAddress=play.example.fr\n",
        );
        assert_eq!(config.name.as_deref(), Some("Mon pack"));
        assert_eq!(config.max_memory, Some(6144));
        assert_eq!(config.min_memory, Some(1024));
        assert_eq!(config.server_address.as_deref(), Some("play.example.fr"));
    }

    #[test]
    fn imports_prism_archive() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::temporary(directory.path());
        let archive_path = directory.path().join("prism.zip");
        write_zip(
            &archive_path,
            &[
                (
                    "mmc-pack.json",
                    "{\"formatVersion\":1,\"components\":[{\"uid\":\"net.minecraft\",\"version\":\"1.20.1\"},{\"uid\":\"net.fabricmc.fabric-loader\",\"version\":\"0.15.11\"}]}",
                ),
                (
                    "instance.cfg",
                    "name=Pack Prism\nMaxMemAlloc=6144\nMinMemAlloc=1024\n",
                ),
                (".minecraft/mods/example.jar", "jar"),
                (".minecraft/saves/world/level.dat", "level"),
                (".minecraft/logs/latest.log", "log"),
            ],
        );

        let report = import_prism_archive(&store, &archive_path, "", None).unwrap();

        assert_eq!(report.format, "Prism / MultiMC");
        assert_eq!(report.instance.name, "Pack Prism");
        assert_eq!(report.instance.version_id, "1.20.1");
        assert_eq!(report.instance.loader, Loader::Fabric);
        assert_eq!(report.instance.loader_version.as_deref(), Some("0.15.11"));
        assert_eq!(report.instance.memory_max, 6144);
        assert_eq!(report.imported_files, 2);
        let game_dir = store.game_dir(&report.instance.id);
        assert!(game_dir.join("mods/example.jar").is_file());
        assert!(game_dir.join("saves/world/level.dat").is_file());
        assert!(!game_dir.join("logs").exists());
    }

    #[test]
    fn imports_nested_prism_archive() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::temporary(directory.path());
        let archive_path = directory.path().join("nested.zip");
        write_zip(
            &archive_path,
            &[
                (
                    "MonPack/mmc-pack.json",
                    "{\"formatVersion\":1,\"components\":[{\"uid\":\"net.minecraft\",\"version\":\"1.21.1\"}]}",
                ),
                ("MonPack/.minecraft/mods/a.jar", "jar"),
            ],
        );

        let report = import_prism_archive(&store, &archive_path, "MonPack/", None).unwrap();

        assert_eq!(report.instance.version_id, "1.21.1");
        assert_eq!(report.imported_files, 1);
        assert!(store
            .game_dir(&report.instance.id)
            .join("mods/a.jar")
            .is_file());
    }

    #[test]
    fn rejects_curseforge_folder() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::temporary(directory.path());
        fs::write(
            directory.path().join("manifest.json"),
            "{\"manifestType\":\"minecraftModpack\"}",
        )
        .unwrap();
        let error = import_prism_folder(&store, directory.path(), None).unwrap_err();
        assert!(error.to_string().contains("CurseForge"));
    }

    fn test_store(root: &Path) -> Store {
        fs::create_dir_all(root).unwrap();
        Store::temporary(root)
    }

    #[test]
    fn detects_launcher_folders() {
        let directory = tempfile::tempdir().unwrap();
        let atl = directory.path().join("atl");
        fs::create_dir_all(&atl).unwrap();
        fs::write(
            atl.join("instance.json"),
            r#"{"id":"1.20.1","launcher":{"name":"X"}}"#,
        )
        .unwrap();
        assert_eq!(detect_folder_format(&atl), FolderFormat::AtLauncher);

        let ftb = directory.path().join("ftb");
        fs::create_dir_all(&ftb).unwrap();
        fs::write(
            ftb.join("instance.json"),
            r#"{"name":"X","packID":130,"versionID":2279}"#,
        )
        .unwrap();
        assert_eq!(detect_folder_format(&ftb), FolderFormat::Ftb);

        let vanilla = directory.path().join("mc");
        fs::create_dir_all(vanilla.join("versions/1.21.1")).unwrap();
        assert_eq!(detect_folder_format(&vanilla), FolderFormat::Minecraft);

        let prism = directory.path().join("prism");
        fs::create_dir_all(&prism).unwrap();
        fs::write(prism.join("mmc-pack.json"), "{}").unwrap();
        assert_eq!(detect_folder_format(&prism), FolderFormat::Prism);

        assert_eq!(
            detect_folder_format(&directory.path().join("empty")),
            FolderFormat::Unknown
        );
    }

    #[test]
    fn imports_atlauncher_folder_with_fake_files() {
        let directory = tempfile::tempdir().unwrap();
        let store = test_store(&directory.path().join("store"));
        let source = directory.path().join("ATL Pack");
        fs::create_dir_all(source.join("mods")).unwrap();
        fs::create_dir_all(source.join("config")).unwrap();
        fs::write(source.join("mods/example.jar"), b"jar").unwrap();
        fs::write(source.join("config/example.toml"), b"cfg").unwrap();
        fs::write(
            source.join("instance.json"),
            r#"{"id":"1.20.1","launcher":{"name":"ATL Pack","loaderVersion":{"type":"Forge","version":"47.2.0"}}}"#,
        )
        .unwrap();

        let report = import_atlauncher_folder(&store, &source, None).unwrap();
        assert_eq!(report.format, "ATLauncher");
        assert_eq!(report.instance.version_id, "1.20.1");
        assert_eq!(report.instance.loader, Loader::Forge);
        assert_eq!(
            report.instance.loader_version.as_deref(),
            Some("1.20.1-47.2.0")
        );
        assert_eq!(report.instance.name, "ATL Pack");
        assert_eq!(report.imported_files, 2);
        assert!(store
            .game_dir(&report.instance.id)
            .join("mods/example.jar")
            .is_file());
        assert!(store.instance(&report.instance.id).is_ok());
    }

    #[test]
    fn imports_ftb_app_folder_using_the_log_line() {
        let directory = tempfile::tempdir().unwrap();
        let store = test_store(&directory.path().join("store"));
        let source = directory.path().join("FTB Pack");
        fs::create_dir_all(source.join("mods")).unwrap();
        fs::create_dir_all(source.join("logs")).unwrap();
        fs::write(source.join("mods/example.jar"), b"jar").unwrap();
        fs::write(
            source.join("logs/latest.log"),
            "[15:00:00] [main/INFO]: Loading Minecraft 1.20.1 with Fabric Loader 0.15.0\n",
        )
        .unwrap();
        fs::write(
            source.join("instance.json"),
            r#"{"name":"FTB Pack","packID":130,"versionID":2279,"minMemory":2048,"maxMemory":6144}"#,
        )
        .unwrap();

        let report = import_ftb_folder(&store, &source, None).unwrap();
        assert_eq!(report.format, "FTB App");
        assert_eq!(report.instance.version_id, "1.20.1");
        assert_eq!(report.instance.loader, Loader::Fabric);
        assert_eq!(report.instance.loader_version.as_deref(), Some("0.15.0"));
        assert_eq!(report.instance.memory_max, 6144);
        assert_eq!(report.imported_files, 1);
    }

    #[test]
    fn rejects_ftb_folder_without_a_usable_log() {
        let directory = tempfile::tempdir().unwrap();
        let store = test_store(&directory.path().join("store"));
        let source = directory.path().join("FTB Pack");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("instance.json"), r#"{"name":"X","packID":1}"#).unwrap();
        let error = import_ftb_folder(&store, &source, None).unwrap_err();
        assert!(error.to_string().contains("FTB App"));
    }

    #[test]
    fn imports_raw_minecraft_folder_from_launcher_profiles() {
        let directory = tempfile::tempdir().unwrap();
        let store = test_store(&directory.path().join("store"));
        let source = directory.path().join(".minecraft");
        let version = source.join("versions/fabric-loader-0.15.0-1.20.1");
        fs::create_dir_all(&version).unwrap();
        fs::write(
            version.join("fabric-loader-0.15.0-1.20.1.json"),
            r#"{"id":"fabric-loader-0.15.0-1.20.1","inheritsFrom":"1.20.1"}"#,
        )
        .unwrap();
        fs::create_dir_all(source.join("mods")).unwrap();
        fs::write(source.join("mods/example.jar"), b"jar").unwrap();
        fs::write(source.join("options.txt"), "renderDistance:12\n").unwrap();
        fs::write(
            source.join("launcher_profiles.json"),
            r#"{"profiles":{"abc":{"lastVersionId":"fabric-loader-0.15.0-1.20.1","lastUsed":"2026-01-01T00:00:00Z"}}}"#,
        )
        .unwrap();

        let report = import_minecraft_folder(&store, &source, Some("Mon pack".into())).unwrap();
        assert_eq!(report.format, "Minecraft");
        assert_eq!(report.instance.name, "Mon pack");
        assert_eq!(report.instance.version_id, "1.20.1");
        assert_eq!(report.instance.loader, Loader::Fabric);
        assert_eq!(report.instance.loader_version.as_deref(), Some("0.15.0"));
        assert_eq!(report.imported_files, 2);
        let game = store.game_dir(&report.instance.id);
        assert!(game.join("mods/example.jar").is_file());
        assert!(game.join("options.txt").is_file());
        assert!(!game.join("versions").exists());
    }

    #[test]
    fn reads_a_single_vanilla_version_folder() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join(".minecraft");
        fs::create_dir_all(source.join("versions/1.21.1")).unwrap();
        let target = minecraft_target(&source).unwrap();
        assert_eq!(target, ("1.21.1".to_string(), Loader::Vanilla, None));
    }

    #[test]
    fn picks_the_newest_version_folder_deterministically() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join(".minecraft");
        for version in ["1.20.1", "1.21.1", "1.9"] {
            fs::create_dir_all(source.join("versions").join(version)).unwrap();
        }
        let target = minecraft_target(&source).unwrap();
        assert_eq!(target.0, "1.21.1");
    }

    #[test]
    fn parses_loader_from_minecraft_logs() {
        assert_eq!(
            parse_loading_line("Loading Minecraft 1.20.1"),
            Some(("1.20.1".to_string(), Loader::Vanilla, None))
        );
        assert_eq!(
            parse_loading_line("INFO: Loading Minecraft 1.20.1 with Forge 47.2.0"),
            Some((
                "1.20.1".to_string(),
                Loader::Forge,
                Some("1.20.1-47.2.0".to_string())
            ))
        );
        assert_eq!(
            parse_loading_line("Loading Minecraft 1.21.1 with NeoForge 21.1.72"),
            Some((
                "1.21.1".to_string(),
                Loader::Neoforge,
                Some("21.1.72".to_string())
            ))
        );
        assert_eq!(
            parse_loading_line("Loading Minecraft 1.20.1 with Quilt Loader 0.23.1"),
            Some((
                "1.20.1".to_string(),
                Loader::Quilt,
                Some("0.23.1".to_string())
            ))
        );
        assert_eq!(parse_loading_line("rien ici"), None);
    }

    #[test]
    fn detects_technic_archives_for_a_clear_error() {
        let directory = tempfile::tempdir().unwrap();
        let technic = directory.path().join("technic.zip");
        write_zip(&technic, &[("bin/modpack.jar", "jar")]);
        assert_eq!(format_of(&technic), Format::Technic);
    }
}
