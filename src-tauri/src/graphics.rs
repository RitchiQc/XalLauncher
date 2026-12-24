//! Choix du moteur graphique par instance.
//!
//! Minecraft 26.2 a introduit un moteur Vulkan expérimental (activable par
//! `preferredGraphicsBackend:"vulkan"` dans `options.txt`) et 26.4 l’a rendu
//! par défaut (`"default"` = Vulkan puis repli OpenGL). Ce module déduit le bon
//! moteur pour une instance, à partir de la version du jeu et des mods
//! installés dans `mods/`, applique la préférence dans `options.txt` juste
//! avant le lancement et expose la décision à l’interface.

use crate::error::Result;
use crate::models::{GraphicsMode, Instance, Loader};
use crate::options;
use crate::store::Store;
use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::Path;

/// Clé d’`options.txt` qui sélectionne le moteur graphique (26.2+).
pub const OPTION_KEY: &str = "preferredGraphicsBackend";

const FIRST_VULKAN_RELEASE: (u32, u32) = (26, 2);
const DEFAULT_VULKAN_RELEASE: (u32, u32) = (26, 4);

/// Version numérique `(majeure, mineure)` d’une version de Minecraft publiée
/// (`26.2`, `26.4.1`, `1.21.11`). Les snapshots (`26w01a`) ne sont pas reconnus.
pub fn parse_release(version_id: &str) -> Option<(u32, u32)> {
    let mut parts = version_id.trim().split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    Some((major, minor))
}

/// `true` dès que la version de Minecraft embarque le moteur Vulkan.
pub fn supports_vulkan(version_id: &str) -> bool {
    parse_release(version_id).is_some_and(|release| release >= FIRST_VULKAN_RELEASE)
}

/// `true` quand Vulkan est le moteur par défaut de la version (26.4+).
pub fn vulkan_is_default(version_id: &str) -> bool {
    parse_release(version_id).is_some_and(|release| release >= DEFAULT_VULKAN_RELEASE)
}

/// Compare la version d’un mod (`0.9.2+26.4`, `1.12.3+fabric`) à un minimum.
/// Renvoie `false` si la version n’est pas exploitable : l’appelant choisit
/// alors le comportement prudent.
pub fn version_at_least(version: &str, major: u32, minor: u32) -> bool {
    let mut parts = version.trim().split('.');
    let Some(parsed_major) = parts.next().and_then(|value| value.parse::<u32>().ok()) else {
        return false;
    };
    let parsed_minor = parts
        .next()
        .and_then(|value| {
            value
                .chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse::<u32>()
                .ok()
        })
        .unwrap_or(0);
    (parsed_major, parsed_minor) >= (major, minor)
}

/// Compare une version `majeure.mineure.patch` (suffixes `+build`/`-beta` ignorés).
pub fn version_at_least_patch(version: &str, major: u32, minor: u32, patch: u32) -> bool {
    let mut parts = version.trim().split('.');
    let number = |value: Option<&str>| -> u32 {
        value
            .map(|item| {
                item.chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
                    .parse::<u32>()
                    .unwrap_or(0)
            })
            .unwrap_or(0)
    };
    let actual = (number(parts.next()), number(parts.next()), number(parts.next()));
    actual >= (major, minor, patch)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModClass {
    /// Fonctionne tel quel avec le moteur Vulkan.
    VulkanReady,
    /// Nécessite un patch (XalVulkan) : prudence, repli OpenGL en mode auto.
    NeedsPatch,
    /// Ne fonctionne qu’avec OpenGL.
    GlOnly,
}

/// Mod installé pertinent pour le choix du moteur graphique.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstalledMod {
    pub id: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedMod {
    pub id: String,
    pub name: &'static str,
    pub version: String,
    pub class: ModClass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Vulkan,
    Opengl,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphicsDecision {
    pub mode: GraphicsMode,
    pub backend: Backend,
    /// Valeur à écrire dans `options.txt` (`"vulkan"`, `"opengl"`, `"default"`),
    /// `None` quand la version ne gère pas cette clé.
    pub options_value: Option<String>,
    pub supports_vulkan: bool,
    /// Codes stables à traduire par l’interface (`auto.no_vulkan`, …).
    pub reasons: Vec<String>,
    pub warnings: Vec<String>,
    pub detected: Vec<DetectedMod>,
}

/// Classe un mod connu. Les mods inconnus ne sont pas retournés.
pub fn classify(mod_id: &str, version: &str) -> Option<(ModClass, &'static str)> {
    match mod_id {
        "sodium" => Some((
            if version_at_least(version, 0, 9) {
                ModClass::VulkanReady
            } else {
                ModClass::NeedsPatch
            },
            "Sodium",
        )),
        "iris" => Some((
            if version_at_least(version, 1, 12) {
                ModClass::VulkanReady
            } else {
                ModClass::GlOnly
            },
            "Iris Shaders",
        )),
        "voxy" => Some((ModClass::GlOnly, "Voxy")),
        "distanthorizons" => Some((ModClass::NeedsPatch, "Distant Horizons")),
        "xalvulkan" => Some((ModClass::VulkanReady, "XalVulkan")),
        _ => None,
    }
}

/// Mod écarté du transfert vers une instance Vulkan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcludedMod {
    pub id: String,
    pub name: String,
    pub version: String,
    /// `gl_only` (OpenGL uniquement) ou `needs_patch` (nécessite XalVulkan).
    pub reason: String,
}

/// Sépare les mods transférables vers une instance Vulkan de ceux à écarter.
/// En mode `strict`, les mods OpenGL uniquement et ceux nécessitant un patch sont
/// toujours exclus ; sinon ils ne le sont que si la version embarque le Vulkan
/// natif (sur 1.21.11–26.1, le chemin XalVulkan garde le rendu OpenGL interne).
pub fn partition_mods(
    version_id: &str,
    mods: &[InstalledMod],
    strict: bool,
) -> (Vec<InstalledMod>, Vec<ExcludedMod>) {
    let enforce = strict || supports_vulkan(version_id);
    let mut kept = Vec::new();
    let mut excluded = Vec::new();
    for installed in mods {
        let rejected = match classify(&installed.id, &installed.version) {
            Some((ModClass::GlOnly, name)) if enforce => Some((name, "gl_only")),
            Some((ModClass::NeedsPatch, name)) if enforce => Some((name, "needs_patch")),
            _ => None,
        };
        match rejected {
            Some((name, reason)) => excluded.push(ExcludedMod {
                id: installed.id.clone(),
                name: name.to_string(),
                version: installed.version.clone(),
                reason: reason.to_string(),
            }),
            None => kept.push(installed.clone()),
        }
    }
    (kept, excluded)
}

fn detected_mods(mods: &[InstalledMod]) -> Vec<DetectedMod> {
    mods.iter()
        .filter_map(|installed| {
            classify(&installed.id, &installed.version).map(|(class, name)| DetectedMod {
                id: installed.id.clone(),
                name,
                version: installed.version.clone(),
                class,
            })
        })
        .collect()
}

/// Résout le moteur graphique pour une instance (fonction pure, testée).
pub fn resolve(
    version_id: &str,
    loader: Loader,
    mode: GraphicsMode,
    mods: &[InstalledMod],
) -> GraphicsDecision {
    let detected = detected_mods(mods);
    if loader == Loader::Horizon {
        return GraphicsDecision {
            mode,
            backend: Backend::Opengl,
            options_value: None,
            supports_vulkan: false,
            reasons: vec!["horizon.managed".into()],
            warnings: Vec::new(),
            detected,
        };
    }
    let patched_vulkan = detected.iter().any(|item| item.id == "xalvulkan");
    let native_vulkan = supports_vulkan(version_id);
    let supports = native_vulkan || patched_vulkan;
    // XalVulkan compose la frame OpenGL du jeu vers la swapchain Vulkan : le rendu
    // reste sur le chemin OpenGL interne, donc les mods « OpenGL only » et « à
    // patcher » continuent de fonctionner. Seul le Vulkan natif (26.2+) les bloque.
    let gl_path_kept = patched_vulkan && !native_vulkan;
    let gl_only: Vec<&str> = detected
        .iter()
        .filter(|item| item.class == ModClass::GlOnly)
        .map(|item| item.name)
        .collect();
    let needs_patch: Vec<&str> = detected
        .iter()
        .filter(|item| item.class == ModClass::NeedsPatch)
        .map(|item| item.name)
        .collect();
    let default_vulkan = vulkan_is_default(version_id);
    let mut reasons: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    let backend = match mode {
        GraphicsMode::OpenGl => {
            reasons.push("forced.opengl".into());
            Backend::Opengl
        }
        GraphicsMode::Vulkan => {
            if !supports {
                warnings.push("forced.vulkan_unsupported".into());
                reasons.push("auto.no_vulkan".into());
                Backend::Opengl
            } else if !gl_only.is_empty() && !gl_path_kept {
                warnings.push("forced.vulkan_gl_only_mods".into());
                reasons.push("auto.gl_only_mods".into());
                Backend::Opengl
            } else {
                if !needs_patch.is_empty() {
                    warnings.push("forced.vulkan_needs_patch_mods".into());
                }
                reasons.push("forced.vulkan".into());
                Backend::Vulkan
            }
        }
        GraphicsMode::Auto => {
            if !supports {
                reasons.push("auto.no_vulkan".into());
                Backend::Opengl
            } else if !gl_only.is_empty() && !gl_path_kept {
                reasons.push("auto.gl_only_mods".into());
                Backend::Opengl
            } else if !needs_patch.is_empty() && !gl_path_kept {
                reasons.push("auto.needs_patch_mods".into());
                Backend::Opengl
            } else if default_vulkan {
                reasons.push("auto.vulkan_default".into());
                Backend::Vulkan
            } else if gl_path_kept {
                reasons.push("auto.vulkan_via_xalvulkan".into());
                Backend::Vulkan
            } else {
                reasons.push("auto.vulkan_available".into());
                Backend::Vulkan
            }
        }
    };

    // Chemin Vulkan patché (XalVulkan) : le rendu reste OpenGL en interne. On garde
    // les mods OpenGL (Iris, Sodium 0.8) mais on prévient du coût du readback.
    if gl_path_kept && backend == Backend::Vulkan {
        if gl_only.iter().any(|name| name.contains("Iris")) {
            warnings.push("warn.shaders_gl_only".into());
        }
        if !warnings.iter().any(|warning| warning == "warn.readback_cost") {
            warnings.push("warn.readback_cost".into());
        }
    }

    let options_value = if supports_vulkan(version_id) {
        let value = match backend {
            Backend::Vulkan if default_vulkan && mode == GraphicsMode::Auto => "default",
            Backend::Vulkan => "vulkan",
            Backend::Opengl => "opengl",
        };
        Some(format!("\"{value}\""))
    } else {
        None
    };

    GraphicsDecision {
        mode,
        backend,
        options_value,
        supports_vulkan: supports,
        reasons,
        warnings,
        detected,
    }
}

fn read_entry(archive: &mut zip::ZipArchive<fs::File>, name: &str) -> Option<String> {
    let mut entry = archive.by_name(name).ok()?;
    let mut content = String::new();
    entry.read_to_string(&mut content).ok()?;
    Some(content)
}

fn string_field<'a>(value: &'a serde_json::Value, key: &str) -> &'a str {
    value.get(key).and_then(|item| item.as_str()).unwrap_or("")
}

/// Identifiants de mods déclarés par un jar (Fabric, Quilt, NeoForge, Forge).
fn jar_mods(archive: &mut zip::ZipArchive<fs::File>) -> Vec<InstalledMod> {
    if let Some(content) = read_entry(archive, "fabric.mod.json") {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&content) {
            let id = string_field(&value, "id");
            if !id.is_empty() {
                return vec![InstalledMod {
                    id: id.to_string(),
                    version: string_field(&value, "version").to_string(),
                }];
            }
        }
    }
    if let Some(content) = read_entry(archive, "quilt.mod.json") {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&content) {
            if let Some(loader) = value.get("quilt_loader") {
                let id = string_field(loader, "id");
                if !id.is_empty() {
                    return vec![InstalledMod {
                        id: id.to_string(),
                        version: string_field(loader, "version").to_string(),
                    }];
                }
            }
        }
    }
    for name in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
        let Some(content) = read_entry(archive, name) else {
            continue;
        };
        let Ok(value) = toml::from_str::<toml::Value>(&content) else {
            continue;
        };
        if let Some(mods) = value.get("mods").and_then(|item| item.as_array()) {
            return mods
                .iter()
                .filter_map(|entry| {
                    let id = entry.get("modId")?.as_str()?;
                    Some(InstalledMod {
                        id: id.to_string(),
                        version: entry
                            .get("version")
                            .and_then(|item| item.as_str())
                            .unwrap_or("")
                            .to_string(),
                    })
                })
                .collect();
        }
    }
    Vec::new()
}

/// Mods installés dans `game_dir/mods` (les jars illisibles sont ignorés).
/// Mods contenus dans un jar de `mods/` (nom de fichier + entrées déclarées).
#[derive(Debug, Clone)]
pub struct InstalledJar {
    pub file_name: String,
    pub mods: Vec<InstalledMod>,
}

pub fn read_mod_jars(game_dir: &Path) -> Vec<InstalledJar> {
    let directory = game_dir.join("mods");
    let Ok(entries) = fs::read_dir(&directory) else {
        return Vec::new();
    };
    let mut jars = Vec::new();
    for entry in entries.flatten() {
        let file_name = entry.file_name().to_string_lossy().to_string();
        if !file_name.to_ascii_lowercase().ends_with(".jar") {
            continue;
        }
        let Ok(file) = fs::File::open(entry.path()) else {
            continue;
        };
        let Ok(mut archive) = zip::ZipArchive::new(file) else {
            continue;
        };
        jars.push(InstalledJar {
            file_name,
            mods: jar_mods(&mut archive),
        });
    }
    jars
}

/// Mods déclarés par un jar isolé (hors dossier `mods/`, ex. `mods-disabled/`).
pub fn read_jar_mods(path: &Path) -> Vec<InstalledMod> {
    let Ok(file) = fs::File::open(path) else {
        return Vec::new();
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return Vec::new();
    };
    jar_mods(&mut archive)
}

pub fn read_mods(game_dir: &Path) -> Vec<InstalledMod> {
    read_mod_jars(game_dir)
        .into_iter()
        .flat_map(|jar| jar.mods)
        .collect()
}

/// Écrit `preferredGraphicsBackend` dans `options.txt` avant le lancement.
/// Sans `options.txt` existant, le jeu créera ses options par défaut : on ne
/// touche à rien pour ne pas écraser une configuration encore inexistante.
pub fn prepare(store: &Store, instance: &Instance) -> Result<()> {
    if instance.loader == Loader::Horizon {
        return Ok(());
    }
    let game_dir = store.game_dir(&instance.id);
    let path = game_dir.join("options.txt");
    if !path.is_file() {
        return Ok(());
    }
    let mods = read_mods(&game_dir);
    let decision = resolve(
        &instance.version_id,
        instance.loader,
        instance.graphics_mode,
        &mods,
    );
    let Some(value) = decision.options_value else {
        return Ok(());
    };
    let mut entries = options::read(&path)?;
    if options::get(&entries, OPTION_KEY) == Some(value.as_str()) {
        return Ok(());
    }
    options::set(&mut entries, OPTION_KEY, value);
    options::write(&path, &entries)
}

#[tauri::command]
pub fn instance_graphics_decision(
    id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<GraphicsDecision> {
    let instance = state.store.instance(&id)?;
    let game_dir = state.store.game_dir(&id);
    let mods = read_mods(&game_dir);
    Ok(resolve(
        &instance.version_id,
        instance.loader,
        instance.graphics_mode,
        &mods,
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        classify, parse_release, partition_mods, prepare, read_mods, resolve, supports_vulkan,
        version_at_least, vulkan_is_default, Backend, InstalledMod, ModClass, OPTION_KEY,
    };
    use crate::models::{GraphicsMode, Instance, Loader, ModuleState};
    use crate::store::Store;
    use chrono::Utc;
    use std::fs;
    use std::io::Write;
    use std::path::Path;

    fn mods(entries: &[(&str, &str)]) -> Vec<InstalledMod> {
        entries
            .iter()
            .map(|(id, version)| InstalledMod {
                id: (*id).into(),
                version: (*version).into(),
            })
            .collect()
    }

    fn jar(path: &Path, name: &str, content: &str) {
        let file = fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(content.as_bytes()).unwrap();
        zip.finish().unwrap();
    }

    fn instance(id: &str, version_id: &str, mode: GraphicsMode) -> Instance {
        Instance {
            id: id.into(),
            name: "Test".into(),
            version_id: version_id.into(),
            loader: Loader::Fabric,
            loader_version: None,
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
            modules: ModuleState::default(),
            graphics_mode: mode,
            created_at: Utc::now(),
            last_played_at: None,
            total_play_seconds: 0,
            perf_profile: None,
            perf_optional: Vec::new(),
            perf_experimental: false,
        }
    }

    #[test]
    fn detects_vulkan_capable_releases() {
        assert_eq!(parse_release("26.4.1"), Some((26, 4)));
        assert!(supports_vulkan("26.2"));
        assert!(supports_vulkan("26.4.1"));
        assert!(!supports_vulkan("26.1"));
        assert!(!supports_vulkan("1.21.11"));
        assert!(!supports_vulkan("26.2-pre1"));
        assert!(vulkan_is_default("26.4"));
        assert!(!vulkan_is_default("26.3"));
    }

    #[test]
    fn auto_enables_vulkan_on_26_2_and_keeps_default_on_26_4() {
        let decision = resolve("26.2", Loader::Fabric, GraphicsMode::Auto, &[]);
        assert_eq!(decision.backend, Backend::Vulkan);
        assert_eq!(decision.options_value.as_deref(), Some("\"vulkan\""));
        assert!(decision.reasons.contains(&"auto.vulkan_available".into()));

        let decision = resolve("26.4", Loader::Fabric, GraphicsMode::Auto, &[]);
        assert_eq!(decision.backend, Backend::Vulkan);
        assert_eq!(decision.options_value.as_deref(), Some("\"default\""));
        assert!(decision.reasons.contains(&"auto.vulkan_default".into()));
    }

    #[test]
    fn auto_keeps_opengl_before_vulkan_exists() {
        let decision = resolve("1.21.11", Loader::Fabric, GraphicsMode::Auto, &[]);
        assert_eq!(decision.backend, Backend::Opengl);
        assert_eq!(decision.options_value, None);
        assert!(decision.reasons.contains(&"auto.no_vulkan".into()));
    }

    #[test]
    fn auto_falls_back_on_incompatible_mods() {
        let voxy = mods(&[("voxy", "0.4.0")]);
        let decision = resolve("26.4", Loader::Fabric, GraphicsMode::Auto, &voxy);
        assert_eq!(decision.backend, Backend::Opengl);
        assert_eq!(decision.options_value.as_deref(), Some("\"opengl\""));
        assert!(decision.reasons.contains(&"auto.gl_only_mods".into()));

        let sodium = mods(&[("sodium", "0.8.7+26.1")]);
        let decision = resolve("26.2", Loader::Fabric, GraphicsMode::Auto, &sodium);
        assert_eq!(decision.backend, Backend::Opengl);
        assert!(decision.reasons.contains(&"auto.needs_patch_mods".into()));
    }

    #[test]
    fn vulkan_ready_mods_keep_vulkan() {
        let ready = mods(&[("sodium", "0.9.1+26.4"), ("iris", "1.12.0+26.4")]);
        let decision = resolve("26.4", Loader::Fabric, GraphicsMode::Auto, &ready);
        assert_eq!(decision.backend, Backend::Vulkan);
        assert_eq!(decision.detected.len(), 2);
    }

    #[test]
    fn xalvulkan_allows_sodium_and_iris_on_1_21_11() {
        let mods = mods(&[
            ("xalvulkan", "0.11.1+1.21.11"),
            ("sodium", "0.8.15+mc1.21.11"),
            ("iris", "1.10.8+mc1.21.11"),
        ]);
        let decision = resolve("1.21.11", Loader::Fabric, GraphicsMode::Auto, &mods);
        assert_eq!(decision.backend, Backend::Vulkan);
        assert_eq!(decision.options_value, None);
        assert!(decision
            .reasons
            .contains(&"auto.vulkan_via_xalvulkan".into()));
        assert!(decision.warnings.contains(&"warn.shaders_gl_only".into()));
        assert!(decision.warnings.contains(&"warn.readback_cost".into()));
    }

    #[test]
    fn xalvulkan_without_open_gl_mods_only_warns_about_readback() {
        let mods = mods(&[("xalvulkan", "0.11.1+1.21.11"), ("sodium", "0.8.15")]);
        let decision = resolve("1.21.11", Loader::Fabric, GraphicsMode::Auto, &mods);
        assert_eq!(decision.backend, Backend::Vulkan);
        assert!(!decision.warnings.contains(&"warn.shaders_gl_only".into()));
        assert!(decision.warnings.contains(&"warn.readback_cost".into()));
    }

    #[test]
    fn native_vulkan_still_blocks_open_gl_only_mods_with_xalvulkan() {
        let mods = mods(&[("xalvulkan", "0.11.1+26.4"), ("voxy", "0.4.0")]);
        let decision = resolve("26.4", Loader::Fabric, GraphicsMode::Auto, &mods);
        assert_eq!(decision.backend, Backend::Opengl);
        assert!(decision.reasons.contains(&"auto.gl_only_mods".into()));
    }

    #[test]
    fn forced_modes_are_honoured_or_warned() {
        let decision = resolve("26.4", Loader::Fabric, GraphicsMode::OpenGl, &[]);
        assert_eq!(decision.backend, Backend::Opengl);
        assert_eq!(decision.options_value.as_deref(), Some("\"opengl\""));
        assert!(decision.reasons.contains(&"forced.opengl".into()));

        let decision = resolve("26.1", Loader::Fabric, GraphicsMode::Vulkan, &[]);
        assert_eq!(decision.backend, Backend::Opengl);
        assert!(decision
            .warnings
            .contains(&"forced.vulkan_unsupported".into()));
        assert_eq!(decision.options_value, None);

        let voxy = mods(&[("voxy", "0.4.0")]);
        let decision = resolve("26.4", Loader::Fabric, GraphicsMode::Vulkan, &voxy);
        assert_eq!(decision.backend, Backend::Opengl);
        assert!(decision
            .warnings
            .contains(&"forced.vulkan_gl_only_mods".into()));

        let dh = mods(&[("distanthorizons", "2.3.0")]);
        let decision = resolve("26.4", Loader::Fabric, GraphicsMode::Vulkan, &dh);
        assert_eq!(decision.backend, Backend::Vulkan);
        assert!(decision
            .warnings
            .contains(&"forced.vulkan_needs_patch_mods".into()));
        assert_eq!(decision.options_value.as_deref(), Some("\"vulkan\""));
    }

    #[test]
    fn horizon_instances_are_managed_elsewhere() {
        let decision = resolve("26.3", Loader::Horizon, GraphicsMode::Auto, &[]);
        assert_eq!(decision.reasons, vec!["horizon.managed".to_string()]);
        assert_eq!(decision.options_value, None);
    }

    #[test]
    fn classifies_known_mods() {
        assert_eq!(
            classify("sodium", "0.8.7"),
            Some((ModClass::NeedsPatch, "Sodium"))
        );
        assert_eq!(
            classify("sodium", "0.9.0"),
            Some((ModClass::VulkanReady, "Sodium"))
        );
        assert_eq!(
            classify("iris", "1.11.4+26.1"),
            Some((ModClass::GlOnly, "Iris Shaders"))
        );
        assert_eq!(
            classify("voxy", "0.4.0"),
            Some((ModClass::GlOnly, "Voxy"))
        );
        assert_eq!(classify("unknown", "1.0"), None);
        assert!(version_at_least("1.12.3+fabric", 1, 12));
        assert!(!version_at_least("0.8.7", 0, 9));
        assert!(!version_at_least("", 0, 9));
    }

    #[test]
    fn reads_mods_from_jars() {
        let directory = tempfile::tempdir().unwrap();
        let mods_dir = directory.path().join("mods");
        fs::create_dir_all(&mods_dir).unwrap();
        jar(
            &mods_dir.join("sodium.jar"),
            "fabric.mod.json",
            r#"{"schemaVersion":1,"id":"sodium","version":"0.9.2+26.4"}"#,
        );
        jar(
            &mods_dir.join("voxy.jar"),
            "META-INF/neoforge.mods.toml",
            "modLoader=\"javafml\"\n[[mods]]\nmodId=\"voxy\"\nversion=\"0.4.0\"\n",
        );
        fs::write(mods_dir.join("broken.jar"), b"not a zip").unwrap();
        fs::write(mods_dir.join("disabled.jar.disabled"), b"x").unwrap();
        let found = read_mods(directory.path());
        assert!(found
            .iter()
            .any(|item| item.id == "sodium" && item.version == "0.9.2+26.4"));
        assert!(found
            .iter()
            .any(|item| item.id == "voxy" && item.version == "0.4.0"));
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn prepare_writes_the_option_only_when_options_exist() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::temporary(directory.path());
        let game_dir = store.game_dir("instance");
        fs::create_dir_all(&game_dir).unwrap();
        fs::write(
            game_dir.join("options.txt"),
            "renderDistance:12\npreferredGraphicsBackend:\"default\"\n",
        )
        .unwrap();
        prepare(&store, &instance("instance", "26.2", GraphicsMode::Auto)).unwrap();
        let path = game_dir.join("options.txt");
        let entries = crate::options::read(&path).unwrap();
        assert_eq!(crate::options::get(&entries, OPTION_KEY), Some("\"vulkan\""));
        assert_eq!(crate::options::get(&entries, "renderDistance"), Some("12"));

        prepare(&store, &instance("empty", "26.2", GraphicsMode::Auto)).unwrap();
        assert!(!store.game_dir("empty").join("options.txt").exists());
    }

    #[test]
    fn partitions_vulkan_incompatible_mods() {
        let sample = mods(&[
            ("sodium", "0.8.15+mc1.21.11"),
            ("iris", "1.10.8+mc1.21.11"),
            ("voxy", "0.4.0"),
            ("distanthorizons", "2.3.0"),
            ("lithium", "0.21.4"),
            ("xalvulkan", "1.0.0"),
        ]);
        // 1.21.11 sans mode strict : le chemin XalVulkan garde le rendu OpenGL interne.
        let (kept, excluded) = partition_mods("1.21.11", &sample, false);
        assert_eq!(kept.len(), 6);
        assert!(excluded.is_empty());
        // Mode strict : OpenGL uniquement et patch requis sont écartés.
        let (kept, excluded) = partition_mods("1.21.11", &sample, true);
        let ids: Vec<&str> = excluded.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["sodium", "iris", "voxy", "distanthorizons"]);
        assert_eq!(excluded[0].reason, "needs_patch");
        assert_eq!(excluded[2].reason, "gl_only");
        assert_eq!(kept.len(), 2);
        // Vulkan natif (26.2+) : exclusion sans mode strict.
        let (kept, excluded) = partition_mods("26.2", &sample, false);
        assert_eq!(excluded.len(), 4);
        assert_eq!(kept.len(), 2);
        // Mods à jour : rien à exclure, même en Vulkan natif.
        let current = mods(&[("sodium", "0.9.2+26.4"), ("iris", "1.12.3+fabric")]);
        let (kept, excluded) = partition_mods("26.4", &current, false);
        assert!(excluded.is_empty());
        assert_eq!(kept.len(), 2);
    }
}

