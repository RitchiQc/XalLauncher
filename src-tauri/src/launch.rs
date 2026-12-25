use crate::auth::valid_token;
use crate::download::{download_file, download_file_with_checksum, maven_checksum, Checksum};
use crate::error::{AppError, Result, ResultExt};
use crate::loaders::maven_path;
use crate::models::{GameLog, LaunchResult, ProgressEvent};
use crate::store::Store;
use crate::versions::version_json;
use chrono::Utc;
use futures_util::{stream, StreamExt, TryStreamExt};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};

/// Processus lancés par la session courante du launcher, indexés par identifiant d’instance.
pub(crate) type ProcessMap = std::collections::HashMap<String, Arc<Mutex<Child>>>;

pub(crate) fn emit(app: &AppHandle, label: &str, current: u64, total: u64) {
    let _ = app.emit(
        "download-progress",
        ProgressEvent {
            operation: "launch",
            label,
            current,
            total,
        },
    );
}

pub(crate) fn rules_allow(rules: Option<&Vec<Value>>) -> bool {
    let Some(rules) = rules else {
        return true;
    };
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for rule in rules {
        let os_matches = rule
            .get("os")
            .map(|os| {
                if os["name"] == "windows" && !cfg!(windows) {
                    return false;
                }
                if os["name"] == "osx" && !cfg!(target_os = "macos") {
                    return false;
                }
                if os["name"] == "linux" && !cfg!(target_os = "linux") {
                    return false;
                }
                if os["arch"] == "x86" && !cfg!(target_arch = "x86") {
                    return false;
                }
                true
            })
            .unwrap_or(true);
        let features_match = rule
            .get("features")
            .map(|features| {
                features
                    .as_object()
                    .map(|values| values.values().all(|value| value == &Value::Bool(false)))
                    .unwrap_or(true)
            })
            .unwrap_or(true);
        if os_matches && features_match {
            allowed = rule["action"] == "allow";
        }
    }
    allowed
}

fn validate_artifact_path(path: &str) -> Result<()> {
    let candidate = Path::new(path);
    if candidate.as_os_str().is_empty()
        || candidate.is_absolute()
        || candidate
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(AppError::new("Chemin de bibliothèque distant dangereux"));
    }
    Ok(())
}

fn value_arguments(values: Option<&Vec<Value>>) -> Vec<String> {
    values
        .map(|arguments| {
            arguments
                .iter()
                .filter_map(|argument| {
                    if let Some(value) = argument.as_str() {
                        return Some(value.to_string());
                    }
                    if rules_allow(argument.get("rules").and_then(Value::as_array)) {
                        match argument.get("value") {
                            Some(Value::String(value)) => Some(value.clone()),
                            Some(Value::Array(values)) => Some(
                                values
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .collect::<Vec<_>>()
                                    .join(" "),
                            ),
                            _ => None,
                        }
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) async fn profile_chain(client: &reqwest::Client, profile: Value) -> Result<Vec<Value>> {
    let mut chain = vec![profile.clone()];
    if let Some(parent) = profile["inheritsFrom"].as_str() {
        let mut parents =
            Box::pin(profile_chain(client, version_json(client, parent).await?)).await?;
        chain.append(&mut parents);
    }
    Ok(chain)
}

#[derive(Clone)]
struct AssetJob {
    url: String,
    path: PathBuf,
    sha1: String,
}

pub(crate) async fn download_assets(
    client: &reqwest::Client,
    store: &Store,
    base: &Value,
    app: &AppHandle,
) -> Result<()> {
    let Some(index) = base.get("assetIndex") else {
        return Ok(());
    };
    let id = index["id"].as_str().unwrap_or("legacy");
    let index_path = store
        .root()
        .join("assets")
        .join("indexes")
        .join(format!("{id}.json"));
    download_file(
        client,
        index["url"].as_str().unwrap_or(""),
        &index_path,
        index["sha1"].as_str(),
        None,
        "launch",
        "Index des assets",
    )
    .await?;
    let content = fs::read_to_string(&index_path)?;
    let objects: Value = serde_json::from_str(&content)?;
    let mut jobs = Vec::new();
    for (_, object) in objects["objects"].as_object().into_iter().flatten() {
        let Some(hash) = object["hash"].as_str() else {
            continue;
        };
        if hash.len() < 2 {
            continue;
        }
        jobs.push(AssetJob {
            url: format!(
                "https://resources.download.minecraft.net/{}/{hash}",
                &hash[..2]
            ),
            path: store
                .root()
                .join("assets")
                .join("objects")
                .join(&hash[..2])
                .join(hash),
            sha1: hash.to_string(),
        });
    }
    let total = jobs.len();
    let concurrency = store.settings()?.download_concurrency.clamp(1, 32);
    let completed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    emit(app, "Assets Minecraft", 0, total as u64);
    stream::iter(jobs.into_iter().map(|job| {
        let client = client.clone();
        let app = app.clone();
        let completed = completed.clone();
        async move {
            download_file(
                &client,
                &job.url,
                &job.path,
                Some(&job.sha1),
                None,
                "launch",
                "Asset",
            )
            .await?;
            let current = completed.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if current.is_multiple_of(25) || current == total {
                emit(&app, "Assets Minecraft", current as u64, total as u64);
            }
            Ok::<(), AppError>(())
        }
    }))
    .buffer_unordered(concurrency)
    .try_collect::<Vec<()>>()
    .await?;
    Ok(())
}

pub(crate) async fn download_libraries(
    client: &reqwest::Client,
    store: &Store,
    profiles: &[Value],
    natives_dir: &Path,
    app: &AppHandle,
) -> Result<Vec<PathBuf>> {
    let libraries: Vec<&Value> = profiles
        .iter()
        .filter_map(|profile| profile["libraries"].as_array())
        .flatten()
        .collect();
    let total = libraries.len();
    let mut classpath = Vec::new();
    let mut seen = HashSet::new();
    let mut natives = Vec::new();
    fs::create_dir_all(natives_dir)?;

    for (index, library) in libraries.into_iter().enumerate() {
        if !rules_allow(library.get("rules").and_then(Value::as_array)) {
            continue;
        }
        let name = library["name"].as_str().unwrap_or("");
        let coordinate_path = maven_path(name)?;
        let base_url = library["url"]
            .as_str()
            .unwrap_or("https://libraries.minecraft.net/");
        let artifact = library["downloads"]["artifact"].clone();
        let artifact_path = artifact["path"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| coordinate_path.clone());
        validate_artifact_path(&artifact_path)?;
        if artifact.is_object() || library.get("url").is_some() {
            let path = store.root().join("libraries").join(&artifact_path);
            let url = artifact["url"]
                .as_str()
                .filter(|url| !url.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("{}/{artifact_path}", base_url.trim_end_matches('/')));
            let checksum = match artifact["sha1"].as_str() {
                Some(hash) => Checksum::Sha1(hash.to_string()),
                None => maven_checksum(client, &url).await?,
            };
            download_file_with_checksum(client, &url, &path, Some(&checksum), None, "launch", name)
                .await?;
            if seen.insert(path.clone()) {
                classpath.push(path);
            }
        }

        if let Some(classifier) = library["natives"]
            .get(if cfg!(windows) {
                "windows"
            } else if cfg!(target_os = "macos") {
                "osx"
            } else {
                "linux"
            })
            .and_then(Value::as_str)
        {
            let classifier = classifier.replace(
                "${arch}",
                if cfg!(target_arch = "x86_64") {
                    "64"
                } else {
                    "32"
                },
            );
            if let Some(native) = library["downloads"]["classifiers"].get(&classifier) {
                let path = if let Some(relative) = native["path"].as_str() {
                    validate_artifact_path(relative)?;
                    store.root().join("libraries").join(relative)
                } else {
                    store.root().join("libraries").join(format!(
                        "{}-{}.jar",
                        coordinate_path.trim_end_matches(".jar"),
                        classifier
                    ))
                };
                let url = native["url"]
                    .as_str()
                    .filter(|url| !url.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        format!(
                            "{}/{}",
                            base_url.trim_end_matches('/'),
                            path.file_name().unwrap_or_default().to_string_lossy()
                        )
                    });
                let checksum = match native["sha1"].as_str() {
                    Some(hash) => Checksum::Sha1(hash.to_string()),
                    None => maven_checksum(client, &url).await?,
                };
                download_file_with_checksum(
                    client,
                    &url,
                    &path,
                    Some(&checksum),
                    None,
                    "launch",
                    name,
                )
                .await?;
                natives.push(path);
            }
        }
        if index % 5 == 0 || index + 1 == total {
            emit(
                app,
                "Bibliothèques Minecraft",
                (index + 1) as u64,
                total as u64,
            );
        }
    }
    for native in natives {
        extract_native(&native, natives_dir)?;
    }
    Ok(classpath)
}

fn extract_native(archive: &Path, destination: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        let Some(relative) = entry.enclosed_name() else {
            continue;
        };
        if relative
            .components()
            .next()
            .map(|part| part.as_os_str() == "META-INF")
            .unwrap_or(false)
            || entry.is_dir()
        {
            continue;
        }
        let target = destination.join(relative.file_name().unwrap_or_default());
        let mut output = fs::File::create(target)?;
        std::io::copy(&mut entry, &mut output)?;
    }
    Ok(())
}

pub(crate) async fn download_logging(
    client: &reqwest::Client,
    store: &Store,
    profile: &Value,
) -> Result<()> {
    let file = &profile["logging"]["client"]["file"];
    if let (Some(url), Some(id)) = (file["url"].as_str(), file["id"].as_str()) {
        let path = store.root().join("assets").join("log_configs").join(id);
        download_file(
            client,
            url,
            &path,
            file["sha1"].as_str(),
            None,
            "launch",
            "Configuration des logs",
        )
        .await?;
    }
    Ok(())
}

fn substitute(template: &str, values: &[(String, String)]) -> String {
    values
        .iter()
        .fold(template.to_string(), |result, (key, value)| {
            result.replace(&format!("${{{key}}}"), value)
        })
}

fn ignore_game_jar(jvm: &mut [String], jar_name: &str) {
    if jar_name.is_empty() {
        return;
    }
    for argument in jvm.iter_mut() {
        let Some(list) = argument.strip_prefix("-DignoreList=").map(str::to_string) else {
            continue;
        };
        if list
            .split(',')
            .any(|entry| !entry.trim().is_empty() && jar_name.starts_with(entry.trim()))
        {
            continue;
        }
        argument.push(',');
        argument.push_str(jar_name);
    }
}

/// Classe principale de Minecraft vanilla. Discord reconnaît le jeu officiel lorsqu'un
/// processus `javaw.exe` porte cette chaîne dans sa ligne de commande.
pub(crate) const VANILLA_MAIN_CLASS: &str = "net.minecraft.client.main.Main";

/// Propriété JVM inerte ajoutée aux lancements de loaders (Fabric fournit déjà
/// `-DFabricMcEmu= net.minecraft.client.main.Main`) : elle place la classe principale
/// vanilla sur la ligne de commande du processus pour que Discord rattache la carte au
/// jeu officiel au lieu de la traiter comme une application tierce.
pub(crate) const DISCORD_DETECTION_ARGUMENT: &str = "-DXalDiscord=net.minecraft.client.main.Main";

/// Décide si la propriété de détection Discord doit être ajoutée directement à la ligne
/// de commande. Vanilla porte déjà la classe principale ; un argument placé dans
/// `@jvm-args.txt` reste invisible sur la ligne de commande du processus.
pub(crate) fn needs_discord_hint(main_class: &str, inline_jvm: &[String]) -> bool {
    main_class != VANILLA_MAIN_CLASS
        && !inline_jvm
            .iter()
            .any(|argument| argument.contains(VANILLA_MAIN_CLASS))
}

fn resolve_main_class(profiles: &[Value]) -> Result<String> {
    profiles
        .iter()
        .find_map(|profile| profile["mainClass"].as_str())
        .map(str::to_string)
        .ok_or_else(|| AppError::new("Classe principale Minecraft introuvable"))
}

fn collect_arguments(profiles: &[Value], section: &str) -> Vec<String> {
    let modern: Vec<String> = profiles
        .iter()
        .flat_map(|profile| value_arguments(profile["arguments"][section].as_array()))
        .collect();
    if !modern.is_empty() {
        return modern;
    }
    profiles
        .iter()
        .find_map(|profile| profile["minecraftArguments"].as_str())
        .map(|arguments| arguments.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default()
}

fn quick_play_supported(profiles: &[Value]) -> bool {
    profiles.iter().any(|profile| {
        profile["arguments"]["game"]
            .as_array()
            .map(|arguments| {
                arguments
                    .iter()
                    .any(|argument| match argument.get("value") {
                        Some(Value::String(value)) => value == "--quickPlayMultiplayer",
                        Some(Value::Array(values)) => values
                            .iter()
                            .any(|value| value.as_str() == Some("--quickPlayMultiplayer")),
                        _ => false,
                    })
            })
            .unwrap_or(false)
    })
}

pub(crate) fn normalize_server(value: &str) -> Result<(String, u16)> {
    let value = value.trim();
    if value.is_empty()
        || value.len() > 255
        || value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
        || value.matches(':').count() > 1
    {
        return Err(AppError::new("Adresse de serveur invalide"));
    }
    let (host, port) = match value.rsplit_once(':') {
        Some((host, port)) => (
            host.trim(),
            port.parse::<u16>()
                .map_err(|_| AppError::new("Port de serveur invalide"))?,
        ),
        None => (value, 25565),
    };
    if host.is_empty() || port == 0 {
        return Err(AppError::new("Adresse de serveur invalide"));
    }
    Ok((host.to_string(), port))
}

fn server_arguments(server: &str, quick_play: bool) -> Result<Vec<String>> {
    let (host, port) = normalize_server(server)?;
    if quick_play {
        Ok(vec![
            "--quickPlayMultiplayer".into(),
            format!("{host}:{port}"),
        ])
    } else {
        Ok(vec![
            "--server".into(),
            host,
            "--port".into(),
            port.to_string(),
        ])
    }
}

/// Mode effectif d'une instance : un XalPackPerf est Vulkan par nature, `Auto`
/// y vaut donc `Vulkan` ; seul un `OpenGL` explicite sort du chemin Vulkan.
pub(crate) fn effective_graphics_mode(
    instance: &crate::models::Instance,
) -> crate::models::GraphicsMode {
    match instance.graphics_mode {
        crate::models::GraphicsMode::Auto if instance.perf_profile.is_some() => {
            crate::models::GraphicsMode::Vulkan
        }
        mode => mode,
    }
}

/// XalVulkan n'active la composition GL → Vulkan que sur demande : en mode Vulkan
/// sur 1.21.11–26.1, on ajoute `-Dxalvulkan.compose=auto` si le mod est installé et
/// que l’utilisateur n’a pas déjà fixé ce drapeau. En mode `auto`, XalVulkan compose
/// uniquement si un shaderpack Iris est actif (ou si `XALVULKAN_SCALE < 1`) et
/// bascule à chaud quand l’état des shaders change — sinon le flip OpenGL natif
/// reste actif (aucun coût de copie par frame).
pub(crate) fn xalvulkan_compose_flags(
    version_id: &str,
    mode: crate::models::GraphicsMode,
    game_dir: &Path,
    jvm: &[String],
) -> Vec<String> {
    if mode != crate::models::GraphicsMode::Vulkan || crate::graphics::supports_vulkan(version_id) {
        return Vec::new();
    }
    let installed = crate::graphics::read_mods(game_dir)
        .iter()
        .any(|module| module.id == "xalvulkan");
    if !installed {
        return Vec::new();
    }
    if jvm
        .iter()
        .any(|argument| argument.starts_with("-Dxalvulkan.compose="))
    {
        return Vec::new();
    }
    vec!["-Dxalvulkan.compose=auto".to_string()]
}

/// Flags JVM du Vulkan natif XalVulkan pour les instances XalPackPerf (`vulkan`).
/// Renvoie une liste vide si le mode effectif n'est pas Vulkan, ou si la version
/// de Minecraft, le profil, la version de XalVulkan ou les mods installés ne
/// permettent pas le chemin natif.
pub(crate) fn xalvulkan_native_flags(
    instance: &crate::models::Instance,
    mode: crate::models::GraphicsMode,
    game_dir: &Path,
    jvm: &[String],
) -> Vec<String> {
    if mode != crate::models::GraphicsMode::Vulkan {
        return Vec::new();
    }
    if instance.version_id != "1.21.11" {
        return Vec::new();
    }
    let Some(profile) = instance.perf_profile.as_deref() else {
        return Vec::new();
    };
    if !crate::perf_bundle::is_native_vulkan_profile(profile) {
        return Vec::new();
    }
    if jvm
        .iter()
        .any(|argument| argument.starts_with("-Dxalvulkan.blaze="))
    {
        return Vec::new();
    }
    let mods = crate::graphics::read_mods(game_dir);
    let Some(xalvulkan) = mods
        .iter()
        .find(|module| module.id.eq_ignore_ascii_case("xalvulkan"))
    else {
        return Vec::new();
    };
    if !crate::graphics::version_at_least_patch(&xalvulkan.version, 0, 19, 67) {
        return Vec::new();
    }
    if mods.iter().any(|module| {
        let id = module.id.to_ascii_lowercase();
        id == "voxy" || id == "iris"
    }) {
        return Vec::new();
    }
    if !mods
        .iter()
        .any(|module| module.id.eq_ignore_ascii_case("sodium"))
    {
        return Vec::new();
    }
    let mut flags = vec![
        "-Dxalvulkan.blaze=vulkan".to_string(),
        "-Dxalvulkan.blaze.sodium".to_string(),
    ];
    if crate::graphics::version_at_least_patch(&xalvulkan.version, 0, 19, 72) {
        if !jvm
            .iter()
            .any(|argument| argument.starts_with("-Dxalvulkan.blaze.devicebuffers="))
        {
            flags.push("-Dxalvulkan.blaze.devicebuffers=1".to_string());
        }
        if !jvm
            .iter()
            .any(|argument| argument.starts_with("-Dxalvulkan.blaze.slots="))
        {
            flags.push("-Dxalvulkan.blaze.slots=3".to_string());
        }
    }
    if !jvm
        .iter()
        .any(|argument| argument.starts_with("-Dorg.lwjgl.system.stackSize="))
    {
        flags.push(format!("-Dorg.lwjgl.system.stackSize={LWJGL_STACK_KIB}"));
    }
    flags
}

/// Pile native accordée à LWJGL (Kio) : le défaut de 64 Kio déborde pendant la
/// sonde Vulkan de XalVulkan avec certains pilotes NVIDIA (« Out of stack space »).
pub(crate) const LWJGL_STACK_KIB: u32 = 512;

/// Élargit la pile native LWJGL pour tous les lancements Vulkan (composition
/// XalVulkan ou Vulkan natif), sauf si l'utilisateur l'a déjà réglée.
pub(crate) fn lwjgl_stack_flag(
    version_id: &str,
    mode: crate::models::GraphicsMode,
    game_dir: &Path,
    jvm: &[String],
) -> Option<String> {
    if mode != crate::models::GraphicsMode::Vulkan {
        return None;
    }
    if jvm
        .iter()
        .any(|argument| argument.starts_with("-Dorg.lwjgl.system.stackSize="))
    {
        return None;
    }
    let xalvulkan = crate::graphics::read_mods(game_dir)
        .iter()
        .any(|module| module.id == "xalvulkan");
    let native_vulkan = crate::graphics::supports_vulkan(version_id);
    (xalvulkan || native_vulkan).then(|| format!("-Dorg.lwjgl.system.stackSize={LWJGL_STACK_KIB}"))
}

/// `--enable-native-access=ALL-UNNAMED` (Java 24+, JEP 472) : supprime les
/// avertissements stderr de JNA/LWJGL sur les méthodes natives restreintes.
pub(crate) fn native_access_flag(java_major: u64, jvm: &[String]) -> Option<String> {
    if java_major < 24 {
        return None;
    }
    if jvm
        .iter()
        .any(|argument| argument.starts_with("--enable-native-access"))
    {
        return None;
    }
    Some("--enable-native-access=ALL-UNNAMED".to_string())
}

#[tauri::command]
pub async fn launch_instance(
    id: String,
    account_id: String,
    server_override: Option<String>,
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<LaunchResult> {
    if state
        .processes
        .lock()
        .map_err(|_| AppError::new("Verrou du processus invalide"))?
        .contains_key(&id)
        || crate::hang::running_pid(&state.store, &id).is_some()
    {
        return Err(AppError::new(
            "Cette instance est déjà en cours d’exécution",
        ));
    }
    let instance = state.store.instance(&id)?;
    emit(&app, "Vérification de la session", 0, 1);
    let (account, token) = valid_token(&state, &account_id).await?;
    if instance.loader == crate::models::Loader::Horizon {
        return crate::horizon::launch(
            &state,
            &app,
            &instance,
            &account,
            &token,
            server_override.as_deref(),
        )
        .await;
    }
    let base_profile = version_json(&state.client, &instance.version_id).await?;
    let required_java = base_profile["javaVersion"]["majorVersion"]
        .as_u64()
        .unwrap_or(8);
    let java_major = instance.java_major.map(u64::from).unwrap_or(required_java);
    // Un mod installé peut exiger un loader ou un Java plus récents : message clair
    // plutôt que l'écran rouge de Fabric ou une erreur cryptique au démarrage.
    let preflight_dir = state.store.game_dir(&id);
    crate::perf_bundle::enforce_perf_compatibility(&instance, &preflight_dir);
    crate::perf_bundle::check_requirements(&instance, &preflight_dir, java_major)?;
    let java = match &instance.java_path {
        Some(path) if path.is_file() => path.clone(),
        Some(_) => {
            return Err(AppError::new(
                "Le Java personnalisé de cette instance est introuvable",
            ))
        }
        None => {
            if java_major < required_java {
                return Err(AppError::new(format!(
                    "Cette version de Minecraft nécessite Java {required_java} ou supérieur (Java {java_major} sélectionné)"
                )));
            }
            crate::java::ensure_java(&state.client, &state.store, java_major, Some(&app)).await?
        }
    };
    emit(&app, "Préparation du modloader", 0, 1);
    let (profile_id, profile) =
        crate::loaders::prepare(&state.client, &state.store, &instance, &java, Some(&app)).await?;
    let profiles = profile_chain(&state.client, profile).await?;
    let base = profiles
        .last()
        .ok_or_else(|| AppError::new("Profil Minecraft vide"))?
        .clone();
    let game_dir = state.store.game_dir(&id);
    fs::create_dir_all(&game_dir)?;
    let conflicts = crate::perf_bundle::breaks_conflicts(&game_dir);
    if !conflicts.is_empty() {
        return Err(AppError::new(format!(
            "Mods incompatibles installés : {}. Déplacez l’un des deux jars dans mods-disabled avant de lancer.",
            conflicts.join(" ; ")
        )));
    }
    let natives_dir = state
        .store
        .root()
        .join("versions")
        .join(&instance.version_id)
        .join("natives");
    download_assets(&state.client, &state.store, &base, &app).await?;
    let mut libraries =
        download_libraries(&state.client, &state.store, &profiles, &natives_dir, &app).await?;
    for profile in &profiles {
        download_logging(&state.client, &state.store, profile).await?;
    }

    let base_id = base["id"].as_str().unwrap_or(&instance.version_id);
    let client_download = &base["downloads"]["client"];
    let game_jar = state
        .store
        .root()
        .join("versions")
        .join(base_id)
        .join(format!("{base_id}.jar"));
    let game_checksum = Checksum::Sha1(
        client_download["sha1"]
            .as_str()
            .ok_or_else(|| AppError::new("Jeu Minecraft sans checksum SHA-1"))?
            .to_string(),
    );
    download_file_with_checksum(
        &state.client,
        client_download["url"].as_str().unwrap_or(""),
        &game_jar,
        Some(&game_checksum),
        None,
        "launch",
        "Jeu Minecraft",
    )
    .await?;
    let game_jar_name = game_jar
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    libraries.push(game_jar);
    let main_class = resolve_main_class(&profiles)?;
    let assets_index = base["assetIndex"]["id"].as_str().unwrap_or("legacy");
    let classpath = libraries
        .iter()
        .map(|path| path.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join(";");
    let values = vec![
        ("auth_player_name".into(), account.name.clone()),
        ("auth_session".into(), token.clone()),
        ("auth_uuid".into(), account.id.clone()),
        ("auth_access_token".into(), token),
        ("user_type".into(), "msa".into()),
        ("user_properties".into(), "{}".into()),
        ("version_name".into(), profile_id.clone()),
        ("game_directory".into(), game_dir.to_string_lossy().into()),
        (
            "assets_root".into(),
            state.store.root().join("assets").to_string_lossy().into(),
        ),
        (
            "game_assets".into(),
            state.store.root().join("assets").to_string_lossy().into(),
        ),
        ("assets_index_name".into(), assets_index.into()),
        (
            "version_type".into(),
            base["type"].as_str().unwrap_or("release").into(),
        ),
        ("classpath".into(), classpath),
        (
            "natives_directory".into(),
            natives_dir.to_string_lossy().into(),
        ),
        (
            "library_directory".into(),
            state
                .store
                .root()
                .join("libraries")
                .to_string_lossy()
                .into(),
        ),
        ("launcher_name".into(), "XalLauncher".into()),
        ("launcher_version".into(), env!("CARGO_PKG_VERSION").into()),
        ("classpath_separator".into(), ";".into()),
        ("auth_xuid".into(), String::new()),
        ("clientid".into(), String::new()),
    ];
    let mut jvm = vec![
        format!("-Xms{}M", instance.memory_min),
        format!("-Xmx{}M", instance.memory_max),
    ];
    jvm.extend(
        collect_arguments(&profiles, "jvm")
            .iter()
            .map(|argument| substitute(argument, &values)),
    );
    if !instance.jvm_arguments.trim().is_empty() {
        let custom = shell_words::split(&instance.jvm_arguments)
            .map_err(|error| AppError::new(format!("Arguments JVM invalides : {error}")))?;
        jvm.extend(custom);
    }
    let graphics_mode = effective_graphics_mode(&instance);
    let native_flags = xalvulkan_native_flags(&instance, graphics_mode, &game_dir, &jvm);
    let native_vulkan = !native_flags.is_empty();
    jvm.extend(native_flags);
    if !native_vulkan {
        let compose_flags = xalvulkan_compose_flags(
            &instance.version_id,
            graphics_mode,
            &game_dir,
            &jvm,
        );
        jvm.extend(compose_flags);
    }
    if let Some(flag) = lwjgl_stack_flag(
        &instance.version_id,
        graphics_mode,
        &game_dir,
        &jvm,
    ) {
        jvm.push(flag);
    }
    if let Some(flag) = native_access_flag(java_major, &jvm) {
        jvm.push(flag);
    }
    if instance.modules.branding {
        for (key, value) in [
            ("minecraft.launcher.brand", "XalLauncher"),
            ("minecraft.launcher.version", env!("CARGO_PKG_VERSION")),
        ] {
            let prefix = format!("-D{key}=");
            if !jvm.iter().any(|argument| argument.starts_with(&prefix)) {
                jvm.push(format!("{prefix}{value}"));
            }
        }
    }
    // Réglages Performance : mode automatique (détecté d'après le PC) ou cases manuelles.
    let performance = crate::modules::resolve_performance_with_java(&instance, java_major);
    let performance_cores = if performance.affinity {
        performance
            .affinity_cores
            .or(performance.affinity.then_some(performance.logical_cores))
    } else {
        None
    };
    let mut gc_preset_key: Option<String> = None;
    if performance.jvm {
        let preset = crate::modules::GcPreset::from_key(&performance.gc);
        preset.ensure_supported(java_major)?;
        tracing::info!(
            "Performance : GC {} — {}",
            preset.label(),
            performance.reasons.join(" ; ")
        );
        crate::modules::apply_performance_jvm(&mut jvm, performance_cores, preset, java_major);
        gc_preset_key = Some(preset.key().to_string());
    }
    let gc_log = if performance.gc_scan {
        let path = game_dir.join("logs").join("xal-gc.log");
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::remove_file(&path);
        crate::gc_scan::append_jvm_flags(&mut jvm, java_major, &path);
        Some(path)
    } else {
        None
    };
    ignore_game_jar(&mut jvm, &game_jar_name);
    if !jvm
        .iter()
        .any(|argument| argument == "-cp" || argument == "-classpath")
    {
        jvm.push("-cp".into());
        jvm.push(
            values
                .iter()
                .find(|(key, _)| key == "classpath")
                .map(|(_, value)| value.clone())
                .unwrap_or_default(),
        );
    }
    let mut game = collect_arguments(&profiles, "game")
        .iter()
        .map(|argument| substitute(argument, &values))
        .collect::<Vec<_>>();
    game.retain(|argument| !argument.starts_with("--quickPlay"));
    if !instance.fullscreen {
        game.extend([
            "--width".into(),
            instance.resolution_width.to_string(),
            "--height".into(),
            instance.resolution_height.to_string(),
        ]);
    } else {
        game.push("--fullscreen".into());
    }
    if let Some(server) = server_override
        .as_deref()
        .or(instance.server_address.as_deref())
    {
        game.extend(server_arguments(server, quick_play_supported(&profiles))?);
    }

    let argument_file = state.store.instance_dir(&id).join("jvm-args.txt");
    let estimated_length: usize = jvm.iter().map(|argument| argument.len() + 3).sum();
    let use_argument_file = java_major >= 9 && estimated_length > 12_000;
    if use_argument_file {
        let content = jvm
            .iter()
            .map(|argument| {
                format!(
                    "\"{}\"",
                    argument.replace('\\', "\\\\").replace('"', "\\\"")
                )
            })
            .collect::<Vec<_>>()
            .join("\r\n");
        fs::write(&argument_file, content)?;
    }

    let settings = state.store.settings().unwrap_or_default();
    let inline_jvm: &[String] = if use_argument_file { &[] } else { &jvm };
    let discord_detection = cfg!(windows)
        && settings.discord_enabled
        && settings.discord_detect_game
        && needs_discord_hint(&main_class, inline_jvm);

    let mut command = Command::new(crate::java::game_executable(&java));
    if use_argument_file {
        command.arg(format!("@{}", argument_file.to_string_lossy()));
    } else {
        command.args(&jvm);
    }
    if discord_detection {
        // Hors fichier d'arguments : Discord lit la ligne de commande du processus.
        command.arg(DISCORD_DETECTION_ARGUMENT);
    }
    command
        .arg(main_class)
        .args(game)
        .current_dir(&game_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    emit(&app, "Application des modules", 0, 1);
    crate::graphics::prepare(&state.store, &instance)?;
    if instance.modules.branding {
        crate::branding::ensure(&state.store, &instance)?;
    } else {
        crate::branding::disable(&state.store, &instance)?;
    }
    if instance.modules.auto_backup {
        emit(&app, "Sauvegarde des mondes", 0, 1);
        let store = state.store.clone();
        let backup_instance = id.clone();
        let backup_name = format!(
            "Sauvegarde avant lancement du {}",
            Utc::now().format("%d/%m/%Y %H:%M")
        );
        tokio::task::spawn_blocking(move || {
            crate::backup::create_zip(&store, &backup_instance, backup_name)
        })
        .await
        .map_err(|error| AppError::new(error.to_string()))??;
    }
    emit(&app, "Démarrage de Minecraft", 1, 1);
    let mut child = command
        .spawn()
        .context("Impossible de démarrer le processus Minecraft")?;
    let pid = child.id();
    crate::modules::tune_process(
        pid,
        performance.priority,
        performance.ecoqos,
        performance.affinity,
    );
    let started_at = Utc::now();
    let presence_server = server_override
        .clone()
        .or_else(|| instance.server_address.clone());
    state
        .discord
        .attach(&id, pid, started_at, presence_server, discord_detection);
    state.store.add_running(&id, pid);
    crate::hang::start(
        app.clone(),
        state.store.clone(),
        id.clone(),
        pid,
        Some(java.clone()),
    );
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::new("Sortie Minecraft indisponible"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| AppError::new("Erreur Minecraft indisponible"))?;
    let child = Arc::new(Mutex::new(child));
    state
        .processes
        .lock()
        .map_err(|_| AppError::new("Verrou du processus invalide"))?
        .insert(id.clone(), child.clone());
    let log_file = Arc::new(Mutex::new(fs::File::create(
        state.store.root().join("logs").join(format!("{id}.log")),
    )?));
    forward_logs(
        stdout,
        app.clone(),
        id.clone(),
        log_file.clone(),
        "stdout",
        state.discord.clone(),
    );
    forward_logs(
        stderr,
        app.clone(),
        id.clone(),
        log_file.clone(),
        "stderr",
        state.discord.clone(),
    );
    if let Some(log_path) = gc_log {
        crate::gc_scan::start(
            app.clone(),
            state.store.clone(),
            state.processes.clone(),
            crate::gc_scan::ScanOptions {
                instance_id: id.clone(),
                log_path,
                java_major,
                cores: Some(performance.logical_cores),
                heap_mb: instance.memory_max,
                preset: gc_preset_key.unwrap_or_else(|| performance.gc.clone()),
                shenandoah: performance.shenandoah,
            },
        );
    }
    monitor_process(
        child,
        app.clone(),
        id.clone(),
        state.store.clone(),
        state.processes.clone(),
        Some(argument_file),
        state.discord.clone(),
    );
    let mut instances = state.store.instances()?;
    if let Some(stored) = instances.iter_mut().find(|item| item.id == id) {
        stored.last_played_at = Some(started_at);
    }
    state.store.save_instances(&instances)?;
    if instance.close_on_launch {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.hide();
        }
    }
    Ok(LaunchResult { pid, started_at })
}

pub(crate) fn forward_logs(
    reader: impl Read + Send + 'static,
    app: AppHandle,
    id: String,
    file: Arc<Mutex<fs::File>>,
    stream: &'static str,
    discord: Arc<crate::discord::Discord>,
) {
    std::thread::spawn(move || {
        for line in BufReader::new(reader)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if stream == "stdout" {
                if let Some(event) = crate::discord::server_event(&line) {
                    match event {
                        crate::discord::ServerEvent::Join(host) => {
                            discord.set_server(&id, Some(host))
                        }
                        crate::discord::ServerEvent::Leave => discord.set_server(&id, None),
                    }
                }
            }
            if let Ok(mut file) = file.lock() {
                let _ = writeln!(file, "[{stream}] {line}");
            }
            let _ = app.emit(
                "game-log",
                GameLog {
                    instance_id: &id,
                    line: &line,
                    stream,
                },
            );
        }
    });
}

/// Attend la fin du processus sans garder le verrou pendant l’attente : `stop_game`
/// doit pouvoir tuer le jeu à tout moment, sinon la commande bloque le thread UI.
fn wait_for_exit(child: &Arc<Mutex<Child>>) -> Result<std::process::ExitStatus> {
    loop {
        std::thread::sleep(std::time::Duration::from_millis(400));
        match child.try_lock() {
            Ok(mut handle) => match handle.try_wait() {
                Ok(Some(status)) => return Ok(status),
                Ok(None) => continue,
                Err(error) => return Err(error.into()),
            },
            Err(std::sync::TryLockError::WouldBlock) => continue,
            Err(std::sync::TryLockError::Poisoned(_)) => {
                return Err(AppError::new("Verrou du processus invalide"))
            }
        }
    }
}

pub(crate) fn monitor_process(
    child: Arc<Mutex<Child>>,
    app: AppHandle,
    id: String,
    store: Store,
    processes: Arc<Mutex<ProcessMap>>,
    argument_file: Option<PathBuf>,
    discord: Arc<crate::discord::Discord>,
) {
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        let status = wait_for_exit(&child);
        if let Ok(mut instances) = store.instances() {
            if let Some(instance) = instances.iter_mut().find(|instance| instance.id == id) {
                instance.total_play_seconds += started.elapsed().as_secs();
            }
            let _ = store.save_instances(&instances);
        }
        if let Ok(mut processes) = processes.lock() {
            processes.remove(&id);
        }
        store.remove_running(&id);
        discord.detach(&id);
        if let Some(argument_file) = argument_file {
            let _ = fs::remove_file(argument_file);
        }
        let _ = app.emit(
            "game-exit",
            serde_json::json!({
                "instanceId": id,
                "code": status.as_ref().ok().and_then(|status| status.code()),
                "error": status.err().map(|error| error.to_string()),
            }),
        );
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.show();
        }
    });
}

#[tauri::command]
pub async fn stop_game(
    id: String,
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<()> {
    let processes = state.processes.clone();
    let store = state.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let monitored = processes
            .lock()
            .map(|map| map.contains_key(&id))
            .unwrap_or(false);
        let result = terminate(&processes, &store, &id, false);
        if result.is_ok() && !monitored {
            notify_exit(&app, &id);
        }
        result
    })
    .await
    .map_err(|error| AppError::new(error.to_string()))?
}

/// Ferme de force un jeu figé (taskkill /T : processus + enfants) et nettoie l’état.
#[tauri::command]
pub async fn force_kill_game(
    id: String,
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<()> {
    let processes = state.processes.clone();
    let store = state.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let monitored = processes
            .lock()
            .map(|map| map.contains_key(&id))
            .unwrap_or(false);
        let result = terminate(&processes, &store, &id, true);
        if result.is_ok() && !monitored {
            notify_exit(&app, &id);
        }
        result
    })
    .await
    .map_err(|error| AppError::new(error.to_string()))?
}

/// Instance lancée par une session précédente du launcher (aucun thread de surveillance) :
/// l’interface doit quand même repasser l’instance en « arrêtée ».
fn notify_exit(app: &AppHandle, id: &str) {
    let _ = app.emit(
        "game-exit",
        serde_json::json!({ "instanceId": id, "code": null }),
    );
}

/// Termine le jeu sans jamais bloquer : le verrou des processus est relâché avant le kill.
fn terminate(
    processes: &Arc<Mutex<ProcessMap>>,
    store: &Store,
    id: &str,
    force: bool,
) -> Result<()> {
    let child = processes
        .lock()
        .map_err(|_| AppError::new("Verrou du processus invalide"))?
        .get(id)
        .cloned();
    if let Some(child) = child {
        let mut handle = child
            .lock()
            .map_err(|_| AppError::new("Verrou du processus invalide"))?;
        let pid = handle.id();
        let killed = handle.kill().is_ok();
        if force || !killed {
            crate::hang::taskkill(pid);
        }
        let _ = handle.try_wait();
        drop(handle);
        if force {
            if let Ok(mut map) = processes.lock() {
                map.remove(id);
            }
            store.remove_running(id);
        }
        return Ok(());
    }
    let pid = store
        .running()
        .unwrap_or_default()
        .into_iter()
        .find(|entry| entry.id == id)
        .map(|entry| entry.pid);
    match pid {
        Some(pid) => {
            crate::hang::taskkill(pid);
            store.remove_running(id);
            Ok(())
        }
        None => Err(AppError::coded(
            "notRunning",
            "Cette instance n’est pas en cours d’exécution",
        )),
    }
}

#[tauri::command]
pub async fn running_games(state: tauri::State<'_, crate::AppState>) -> Result<Vec<String>> {
    let processes = state.processes.clone();
    let store = state.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut running: Vec<String> = processes
            .lock()
            .map_err(|_| AppError::new("Verrou du processus invalide"))?
            .keys()
            .cloned()
            .collect();
        for id in crate::hang::live_running(&store) {
            if !running.contains(&id) {
                running.push(id);
            }
        }
        Ok(running)
    })
    .await
    .map_err(|error| AppError::new(error.to_string()))?
}

/// Logs affichés par le launcher : le `latest.log` du jeu (le JVM cesse d’écrire sur la
/// sortie standard après l’ouverture de la fenêtre), sinon la sortie capturée par le launcher.
#[tauri::command]
pub async fn read_instance_log(
    id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<String> {
    let store = state.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let game = store.game_dir(&id).join("logs").join("latest.log");
        let latest = crate::hang::tail_lines(&game, 4_000, 250_000);
        if !latest.trim().is_empty() {
            return Ok(latest);
        }
        Ok(crate::hang::tail_lines(
            &store.root().join("logs").join(format!("{id}.log")),
            4_000,
            250_000,
        ))
    })
    .await
    .map_err(|error| AppError::new(error.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::{
        effective_graphics_mode, ignore_game_jar, lwjgl_stack_flag, native_access_flag,
        needs_discord_hint, quick_play_supported, rules_allow, server_arguments, substitute,
        validate_artifact_path, xalvulkan_compose_flags, xalvulkan_native_flags,
        DISCORD_DETECTION_ARGUMENT, LWJGL_STACK_KIB, VANILLA_MAIN_CLASS,
    };
    use crate::models::GraphicsMode;
    use serde_json::json;
    use std::fs;
    use std::io::Write;

    #[test]
    fn evaluates_platform_rules() {
        assert!(rules_allow(None));
        let windows = vec![json!({"action":"allow","os":{"name":"windows"}})];
        assert_eq!(rules_allow(Some(&windows)), cfg!(windows));
        let forbidden = vec![json!({"action":"disallow","os":{"name":"windows"}})];
        assert_eq!(rules_allow(Some(&forbidden)), !cfg!(windows));
    }

    #[test]
    fn rejects_dangerous_artifact_paths() {
        assert!(validate_artifact_path("org/example/lib/1.0/lib.jar").is_ok());
        assert!(validate_artifact_path("../outside.jar").is_err());
        assert!(validate_artifact_path("org/../../outside.jar").is_err());
        assert!(validate_artifact_path("C:/outside.jar").is_err());
        assert!(validate_artifact_path("/outside.jar").is_err());
        assert!(validate_artifact_path("").is_err());
    }

    #[test]
    fn substitutes_launcher_placeholders() {
        let values = vec![("player".to_string(), "Xaltar".to_string())];
        assert_eq!(
            substitute("--username ${player}", &values),
            "--username Xaltar"
        );
    }

    #[test]
    fn appends_the_real_client_jar_to_the_ignore_list() {
        let mut jvm = vec!["-DignoreList=client-extra,neoforge-21.1.265.jar".to_string()];
        ignore_game_jar(&mut jvm, "1.21.1.jar");
        assert_eq!(
            jvm[0],
            "-DignoreList=client-extra,neoforge-21.1.265.jar,1.21.1.jar"
        );
        let mut covered = vec!["-DignoreList=client-extra,1.21.1.jar".to_string()];
        ignore_game_jar(&mut covered, "1.21.1.jar");
        assert_eq!(covered[0], "-DignoreList=client-extra,1.21.1.jar");
        let mut vanilla = vec!["-Xmx4096M".to_string()];
        ignore_game_jar(&mut vanilla, "1.21.1.jar");
        assert_eq!(vanilla[0], "-Xmx4096M");
    }

    #[test]
    fn detects_quick_play_support() {
        let legacy = vec![json!({"arguments": {"game": ["--username", "${auth_player_name}"]}})];
        assert!(!quick_play_supported(&legacy));
        let modern = vec![json!({
            "arguments": {
                "game": [{
                    "rules": [{"action": "allow", "features": {"is_quick_play_multiplayer": true}}],
                    "value": ["--quickPlayMultiplayer", "${quickPlayMultiplayer}"]
                }]
            }
        })];
        assert!(quick_play_supported(&modern));
    }

    #[test]
    fn builds_server_arguments_for_both_protocols() {
        assert_eq!(
            server_arguments("play.example.fr:25565", true).unwrap(),
            vec!["--quickPlayMultiplayer", "play.example.fr:25565"]
        );
        assert_eq!(
            server_arguments("play.example.fr", true).unwrap(),
            vec!["--quickPlayMultiplayer", "play.example.fr:25565"]
        );
        assert_eq!(
            server_arguments("play.example.fr:25566", false).unwrap(),
            vec!["--server", "play.example.fr", "--port", "25566"]
        );
        assert!(server_arguments("play.example.fr:25565:25565", true).is_err());
        assert!(server_arguments("play.example.fr:0", true).is_err());
        assert!(server_arguments("", true).is_err());
    }

    #[test]
    fn adds_the_discord_hint_only_for_loaders_missing_the_main_class() {
        assert!(
            !needs_discord_hint(VANILLA_MAIN_CLASS, &[]),
            "vanilla porte déjà la classe principale sur la ligne de commande"
        );
        let fabric = vec!["-DFabricMcEmu= net.minecraft.client.main.Main".to_string()];
        assert!(!needs_discord_hint(
            "net.fabricmc.loader.impl.launch.knot.KnotClient",
            &fabric
        ));
        let neoforge = vec!["-DignoreList=client-extra".to_string()];
        assert!(needs_discord_hint(
            "cpw.mods.bootstraplauncher.BootstrapLauncher",
            &neoforge
        ));
        assert!(needs_discord_hint(
            "net.minecraft.launchwrapper.Launch",
            &[]
        ));
    }

    #[test]
    fn discord_hint_carries_the_vanilla_main_class() {
        assert!(DISCORD_DETECTION_ARGUMENT.contains(VANILLA_MAIN_CLASS));
        assert!(DISCORD_DETECTION_ARGUMENT.starts_with("-D"));
    }

    #[test]
    fn enables_xalvulkan_compose_only_in_vulkan_mode() {
        let directory = tempfile::tempdir().unwrap();
        let mods = directory.path().join("mods");
        fs::create_dir_all(&mods).unwrap();
        let file = fs::File::create(mods.join("xalvulkan-0.11.1+1.21.11.jar")).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(br#"{"schemaVersion":1,"id":"xalvulkan","version":"0.11.1+1.21.11"}"#)
            .unwrap();
        zip.finish().unwrap();

        assert_eq!(
            xalvulkan_compose_flags("1.21.11", GraphicsMode::Vulkan, directory.path(), &[]),
            vec!["-Dxalvulkan.compose=auto".to_string()]
        );
        assert!(
            xalvulkan_compose_flags("1.21.11", GraphicsMode::Auto, directory.path(), &[])
                .is_empty()
        );
        let fixed = vec!["-Dxalvulkan.compose=false".to_string()];
        assert!(
            xalvulkan_compose_flags("1.21.11", GraphicsMode::Vulkan, directory.path(), &fixed)
                .is_empty()
        );
        assert!(
            xalvulkan_compose_flags("26.2", GraphicsMode::Vulkan, directory.path(), &[]).is_empty()
        );
        let empty = tempfile::tempdir().unwrap();
        assert!(
            xalvulkan_compose_flags("1.21.11", GraphicsMode::Vulkan, empty.path(), &[]).is_empty()
        );
    }

    fn write_test_mod(mods: &std::path::Path, file_name: &str, id: &str, version: &str) {
        let file = fs::File::create(mods.join(file_name)).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(format!(r#"{{"schemaVersion":1,"id":"{id}","version":"{version}"}}"#).as_bytes())
            .unwrap();
        zip.finish().unwrap();
    }

    fn perf_instance(profile: &str) -> crate::models::Instance {
        serde_json::from_value(json!({
            "id": "i",
            "name": "n",
            "versionId": "1.21.11",
            "loader": "fabric",
            "loaderVersion": "0.20.1",
            "color": "#fff",
            "memoryMin": 512,
            "memoryMax": 4096,
            "resolutionWidth": 1280,
            "resolutionHeight": 720,
            "fullscreen": false,
            "closeOnLaunch": false,
            "createdAt": "2026-01-01T00:00:00Z",
            "perfProfile": profile
        }))
        .unwrap()
    }

    fn perf_instance_with_mode(profile: &str, mode: &str) -> crate::models::Instance {
        let mut instance = perf_instance(profile);
        instance.graphics_mode = serde_json::from_value(json!(mode)).unwrap();
        instance
    }

    #[test]
    fn perf_pack_auto_is_vulkan_and_opengl_is_honoured() {
        let directory = tempfile::tempdir().unwrap();
        let mods = directory.path().join("mods");
        fs::create_dir_all(&mods).unwrap();
        write_test_mod(
            &mods,
            "xalvulkan-0.19.72+1.21.11.jar",
            "xalvulkan",
            "0.19.72+1.21.11",
        );
        write_test_mod(&mods, "sodium-0.8.12.jar", "sodium", "0.8.12+mc1.21.11");

        // `Auto` sur un XalPackPerf vaut `Vulkan` : flags blaze natifs présents.
        let auto = perf_instance_with_mode("vulkan", "auto");
        let mode = effective_graphics_mode(&auto);
        assert_eq!(mode, GraphicsMode::Vulkan);
        assert!(!xalvulkan_native_flags(&auto, mode, directory.path(), &[]).is_empty());

        // `OpenGL` explicite : aucun flag Vulkan/XalVulkan, aucun stack LWJGL.
        let opengl = perf_instance_with_mode("vulkan", "opengl");
        let mode = effective_graphics_mode(&opengl);
        assert_eq!(mode, GraphicsMode::OpenGl);
        assert!(xalvulkan_native_flags(&opengl, mode, directory.path(), &[]).is_empty());
        assert!(xalvulkan_compose_flags("1.21.11", mode, directory.path(), &[]).is_empty());
        assert_eq!(lwjgl_stack_flag("1.21.11", mode, directory.path(), &[]), None);

        // Hors XalPackPerf, `Auto` reste `Auto`.
        let mut plain = perf_instance_with_mode("vulkan", "auto");
        plain.perf_profile = None;
        assert_eq!(effective_graphics_mode(&plain), GraphicsMode::Auto);
    }

    #[test]
    fn xalvulkan_native_flags_for_perf_pack() {
        let directory = tempfile::tempdir().unwrap();
        let mods = directory.path().join("mods");
        fs::create_dir_all(&mods).unwrap();
        write_test_mod(&mods, "xalvulkan-0.19.67+1.21.11.jar", "xalvulkan", "0.19.67+1.21.11");
        write_test_mod(&mods, "sodium-0.8.12.jar", "sodium", "0.8.12+mc1.21.11");

        let instance = perf_instance("vulkan");
        let mode = effective_graphics_mode(&instance);
        assert_eq!(mode, GraphicsMode::Vulkan);
        let flags = xalvulkan_native_flags(&instance, mode, directory.path(), &[]);
        assert_eq!(
            flags,
            vec![
                "-Dxalvulkan.blaze=vulkan".to_string(),
                "-Dxalvulkan.blaze.sodium".to_string(),
                format!("-Dorg.lwjgl.system.stackSize={LWJGL_STACK_KIB}"),
            ]
        );
        let stacked = vec![format!("-Dorg.lwjgl.system.stackSize={LWJGL_STACK_KIB}")];
        assert_eq!(
            xalvulkan_native_flags(&instance, mode, directory.path(), &stacked).len(),
            2
        );
        // Override manuel respecté.
        let manual = vec!["-Dxalvulkan.blaze=opengl".to_string()];
        assert!(xalvulkan_native_flags(&instance, mode, directory.path(), &manual).is_empty());
        // Profil shaders désactivé / non natif.
        assert!(xalvulkan_native_flags(
            &perf_instance("vulkan-shaders"),
            GraphicsMode::Vulkan,
            directory.path(),
            &[]
        )
        .is_empty());
        assert!(xalvulkan_native_flags(
            &crate::models::Instance {
                perf_profile: None,
                ..perf_instance("vulkan")
            },
            GraphicsMode::Vulkan,
            directory.path(),
            &[]
        )
        .is_empty());
    }

    #[test]
    fn xalvulkan_native_flags_enable_validated_perf_flags_on_0_19_72() {
        let directory = tempfile::tempdir().unwrap();
        let mods = directory.path().join("mods");
        fs::create_dir_all(&mods).unwrap();
        write_test_mod(&mods, "xalvulkan-0.19.72+1.21.11.jar", "xalvulkan", "0.19.72+1.21.11");
        write_test_mod(&mods, "sodium-0.8.12.jar", "sodium", "0.8.12+mc1.21.11");
        let instance = perf_instance("vulkan");
        let mode = effective_graphics_mode(&instance);
        let flags = xalvulkan_native_flags(&instance, mode, directory.path(), &[]);
        assert_eq!(
            flags,
            vec![
                "-Dxalvulkan.blaze=vulkan".to_string(),
                "-Dxalvulkan.blaze.sodium".to_string(),
                "-Dxalvulkan.blaze.devicebuffers=1".to_string(),
                "-Dxalvulkan.blaze.slots=3".to_string(),
                format!("-Dorg.lwjgl.system.stackSize={LWJGL_STACK_KIB}"),
            ]
        );

        // Override manuel respecté pour l'A/B.
        let manual = vec![
            "-Dxalvulkan.blaze.devicebuffers=0".to_string(),
            "-Dxalvulkan.blaze.slots=2".to_string(),
        ];
        let flags = xalvulkan_native_flags(&instance, mode, directory.path(), &manual);
        assert!(!flags.iter().any(|flag| flag.contains("devicebuffers")));
        assert!(!flags.iter().any(|flag| flag.contains("slots=")));
        assert!(flags.iter().any(|flag| flag == "-Dxalvulkan.blaze=vulkan"));
    }

    #[test]
    fn xalvulkan_native_flags_require_recent_xalvulkan_sodium_and_no_blockers() {
        let directory = tempfile::tempdir().unwrap();
        let mods = directory.path().join("mods");
        fs::create_dir_all(&mods).unwrap();
        write_test_mod(&mods, "xalvulkan-old.jar", "xalvulkan", "0.19.65+1.21.11");
        write_test_mod(&mods, "sodium.jar", "sodium", "0.8.12+mc1.21.11");
        let instance = perf_instance("vulkan");
        let mode = effective_graphics_mode(&instance);
        assert!(xalvulkan_native_flags(&instance, mode, directory.path(), &[]).is_empty());

        // XalVulkan récent mais Sodium absent.
        fs::remove_file(mods.join("xalvulkan-old.jar")).unwrap();
        fs::remove_file(mods.join("sodium.jar")).unwrap();
        write_test_mod(&mods, "xalvulkan.jar", "xalvulkan", "0.19.67+1.21.11");
        assert!(xalvulkan_native_flags(&instance, mode, directory.path(), &[]).is_empty());
        write_test_mod(&mods, "sodium.jar", "sodium", "0.8.12+mc1.21.11");
        assert!(!xalvulkan_native_flags(&instance, mode, directory.path(), &[]).is_empty());

        // Iris ou Voxy installés : pas de natif.
        write_test_mod(&mods, "iris.jar", "iris", "1.10.8+mc1.21.11");
        assert!(xalvulkan_native_flags(&instance, mode, directory.path(), &[]).is_empty());
        fs::remove_file(mods.join("iris.jar")).unwrap();
        write_test_mod(&mods, "voxy.jar", "voxy", "0.2.16-beta");
        assert!(xalvulkan_native_flags(&instance, mode, directory.path(), &[]).is_empty());
    }

    #[test]
    fn raises_the_lwjgl_stack_for_vulkan_launches() {
        let directory = tempfile::tempdir().unwrap();
        let mods = directory.path().join("mods");
        fs::create_dir_all(&mods).unwrap();
        let file = fs::File::create(mods.join("xalvulkan-0.11.1+1.21.11.jar")).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(br#"{"schemaVersion":1,"id":"xalvulkan","version":"0.11.1+1.21.11"}"#)
            .unwrap();
        zip.finish().unwrap();

        let expected = format!("-Dorg.lwjgl.system.stackSize={LWJGL_STACK_KIB}");
        assert_eq!(
            lwjgl_stack_flag("1.21.11", GraphicsMode::Vulkan, directory.path(), &[]).as_deref(),
            Some(expected.as_str())
        );
        assert_eq!(
            lwjgl_stack_flag("1.21.11", GraphicsMode::Auto, directory.path(), &[]),
            None
        );
        let fixed = vec!["-Dorg.lwjgl.system.stackSize=256".to_string()];
        assert_eq!(
            lwjgl_stack_flag("1.21.11", GraphicsMode::Vulkan, directory.path(), &fixed),
            None
        );
        // Vulkan natif de Minecraft 26.2+, même sans XalVulkan.
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(
            lwjgl_stack_flag("26.2", GraphicsMode::Vulkan, empty.path(), &[]).as_deref(),
            Some(expected.as_str())
        );
        assert_eq!(
            lwjgl_stack_flag("1.21.11", GraphicsMode::Vulkan, empty.path(), &[]),
            None
        );
    }

    #[test]
    fn adds_native_access_on_java_24_and_later() {
        assert_eq!(
            native_access_flag(24, &[]).as_deref(),
            Some("--enable-native-access=ALL-UNNAMED")
        );
        assert_eq!(
            native_access_flag(25, &[]).as_deref(),
            Some("--enable-native-access=ALL-UNNAMED")
        );
        assert_eq!(native_access_flag(21, &[]), None);
        let fixed = vec!["--enable-native-access=ALL-UNNAMED".to_string()];
        assert_eq!(native_access_flag(25, &fixed), None);
    }
}
