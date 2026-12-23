use crate::error::Result;
use crate::models::{CrashCause, CrashReport};
use crate::store::Store;
use chrono::{DateTime, Utc};
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Première ligne d’un client Java (Fabric, Quilt, NeoForge) dans le journal.
const SESSION_START_MARKER: &str = "loading minecraft";
/// Le client a dépassé le chargement des ressources et atteint l’écran-titre.
const STARTUP_COMPLETED_MARKER: &str = "sound engine started";

pub fn diagnose(store: &Store, instance_id: &str) -> Result<CrashReport> {
    let logs_dir = store.root().join("logs");
    let game_dir = store.game_dir(instance_id);
    let mut text = String::new();
    if let Ok(content) = fs::read_to_string(logs_dir.join(format!("{instance_id}.log"))) {
        text.push_str(&content);
    }
    if let Ok(content) = fs::read_to_string(game_dir.join("logs").join("latest.log")) {
        text.push_str(&content);
    }
    let session_start = store
        .instance(instance_id)
        .ok()
        .and_then(|instance| instance.last_played_at)
        .and_then(system_time);
    let crash_file = newest_crash_report(&game_dir, session_start);
    if let Some(path) = &crash_file {
        if let Ok(content) = fs::read_to_string(path) {
            text.push_str(&content);
        }
    }
    let report = analyze(
        instance_id,
        &text,
        crash_file
            .as_ref()
            .map(|path| path.to_string_lossy().to_string()),
    );
    let _ = fs::create_dir_all(&logs_dir);
    if let Ok(json) = serde_json::to_vec_pretty(&report) {
        let _ = fs::write(logs_dir.join(format!("{instance_id}-diagnosis.json")), json);
    }
    Ok(report)
}

#[tauri::command]
pub fn diagnose_crash(
    instance_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<CrashReport> {
    diagnose(&state.store, &instance_id)
}

fn system_time(moment: DateTime<Utc>) -> Option<SystemTime> {
    let millis = u64::try_from(moment.timestamp_millis()).ok()?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_millis(millis))
}

/// Rapport de crash écrit **pendant** la session : tout fichier antérieur au dernier
/// lancement est ignoré, sinon un vieux crash est présenté comme la cause de l’échec.
fn newest_crash_report(game_dir: &Path, since: Option<SystemTime>) -> Option<PathBuf> {
    let entries = fs::read_dir(game_dir.join("crash-reports")).ok()?;
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("crash-"))
        .filter_map(|entry| {
            let modified = entry.metadata().and_then(|meta| meta.modified()).ok()?;
            if since.is_some_and(|cutoff| modified < cutoff) {
                return None;
            }
            Some((modified, entry.path()))
        })
        .collect();
    files.sort_by_key(|(modified, _)| *modified);
    files.pop().map(|(_, path)| path)
}

pub fn analyze(instance_id: &str, text: &str, crash_file: Option<String>) -> CrashReport {
    let lower = text.to_lowercase();
    let mut causes = Vec::new();

    if lower.contains("out of stack space") {
        causes.push(CrashCause {
            id: "lwjgl_stack".into(),
            title: "Pile native LWJGL saturée (Vulkan)".into(),
            detail: "La pile native hors-tas de LWJGL (64 Kio par défaut) a débordé pendant l’initialisation Vulkan, fréquent avec un pilote NVIDIA. Minecraft masque ensuite l’erreur par une NullPointerException (MC-307905).".into(),
            action: "Utilisez la dernière version de XalLauncher : elle ajoute -Dorg.lwjgl.system.stackSize=512 aux lancements Vulkan. Sinon ajoutez cet argument dans les arguments JVM de l’instance, ou passez en mode graphique OpenGL.".into(),
        });
    } else if lower.contains("outofmemoryerror") || lower.contains("java heap space") {
        causes.push(CrashCause {
            id: "memory".into(),
            title: "Mémoire insuffisante".into(),
            detail: "La JVM a manqué de mémoire pendant le chargement du jeu ou des mods.".into(),
            action: "Augmentez la mémoire maximale de l’instance (4 Go minimum, 6 à 8 Go avec des mods).".into(),
        });
    }
    if lower.contains("unsupportedclassversionerror")
        || lower.contains("requires java")
        || lower.contains("compiled by a more recent version")
    {
        causes.push(CrashCause {
            id: "java".into(),
            title: "Version de Java incompatible".into(),
            detail: "Le jeu ou un mod a été compilé pour une version de Java plus récente.".into(),
            action: "Vérifiez la version Java détectée pour cette instance ou laissez XalLauncher installer Temurin.".into(),
        });
    }
    if lower.contains("missing or unsupported mandatory dependencies")
        || lower.contains("requires mod")
        || lower.contains("mod resolution encountered an incompatible mod set")
        || lower.contains("incompatible mods found")
        || lower.contains("mod resolution failed")
        || lower.contains("yet a conflicting version is present")
        || lower.contains("is incompatible with any version of mod")
    {
        causes.push(CrashCause {
            id: "dependency".into(),
            title: "Mods incompatibles ou dépendance manquante".into(),
            detail: "Un mod installé réclame une dépendance absente, ou deux mods déclarent être incompatibles (breaks).".into(),
            action: "Désactivez l’un des deux mods (dossier mods-disabled) ou installez la dépendance demandée depuis l’onglet Mods.".into(),
        });
    }
    if lower.contains("duplicatemodsfoundexception") || lower.contains("duplicate mods") {
        causes.push(CrashCause {
            id: "duplicate".into(),
            title: "Mods en double".into(),
            detail: "Plusieurs fichiers fournissent le même mod.".into(),
            action: "Supprimez les versions en double dans le dossier mods de l’instance.".into(),
        });
    }
    if lower.contains("mixin apply failed")
        || lower.contains("mixinapplyerror")
        || lower.contains("mixin transformation")
    {
        causes.push(CrashCause {
            id: "mixin".into(),
            title: "Conflit Mixin".into(),
            detail: "Un mod tente de modifier une classe déjà transformée par un autre mod.".into(),
            action: "Désactivez les mods les plus récemment ajoutés ou mettez-les à jour.".into(),
        });
    }
    if reports_graphics_failure(text, &lower) {
        causes.push(CrashCause {
            id: "graphics".into(),
            title: "Problème graphique".into(),
            detail: "La création de la fenêtre ou du contexte OpenGL a échoué.".into(),
            action: "Mettez à jour le pilote de votre carte graphique et évitez les surcouches d’affichage.".into(),
        });
    }
    if reports_server_pack_failure(&lower) {
        causes.push(CrashCause {
            id: "server_pack".into(),
            title: "Resource pack du serveur invalide".into(),
            detail: "Le pack de ressources envoyé par le serveur n’a pas pu être chargé : URL de téléchargement introuvable (« hôte inconnu ») ou pack.mcmeta sans min_format/max_format (obligatoires depuis 1.21.9 quand pack_format dépasse 64).".into(),
            action: "Signalez-le au serveur (resource-pack dans server.properties et pack.mcmeta du pack) : le jeu reste jouable sans ce pack.".into(),
        });
    }
    if lower.contains("could not find or load main class")
        || lower.contains("invalid or corrupt jarfile")
        || lower.contains("unable to access jarfile")
    {
        causes.push(CrashCause {
            id: "install".into(),
            title: "Installation corrompue".into(),
            detail: "Le classpath ou un fichier du jeu est introuvable ou corrompu.".into(),
            action: "Relancez l’instance pour retélécharger les fichiers, ou recréez l’instance."
                .into(),
        });
    }
    if lower.contains("resolutionexception") && lower.contains("export package") {
        causes.push(CrashCause {
            id: "jpms".into(),
            title: "Modules Java en conflit".into(),
            detail: "Le jar Minecraft a été chargé deux fois dans la couche de modules NeoForge/Forge (ignoreList incomplet).".into(),
            action: "Mettez XalLauncher à jour puis relancez l’instance ; le lancement reconfigure seul les modules du modloader.".into(),
        });
    }
    if lower.contains("address already in use") {
        causes.push(CrashCause {
            id: "port".into(),
            title: "Port déjà utilisé".into(),
            detail: "Un autre processus utilise le port réseau demandé.".into(),
            action: "Fermez l’autre instance de Minecraft ou choisissez un autre port.".into(),
        });
    }
    if causes.is_empty() {
        if lower.contains(SESSION_START_MARKER) && !lower.contains(STARTUP_COMPLETED_MARKER) {
            causes.push(CrashCause {
                id: "startup".into(),
                title: "Arrêt pendant le démarrage".into(),
                detail: "Le jeu s’est arrêté avant l’écran-titre, sans rapport de crash Java : un mod ou le moteur graphique interrompt le chargement des ressources.".into(),
                action: "Déplacez dans mods-disabled le dernier mod ajouté (pack performance, XalVulkan, XalOptimizer…), relancez, puis réactivez-les un par un.".into(),
            });
        } else {
            causes.push(CrashCause {
                id: "unknown".into(),
                title: "Cause non identifiée".into(),
                detail: "Aucun motif connu n’a été détecté dans les journaux.".into(),
                action: "Consultez l’extrait de journal ci-dessous et le rapport de crash complet."
                    .into(),
            });
        }
    }

    let summary = if crash_file.is_some() {
        first_line(text, "description:").or_else(|| first_line(text, "exception in thread"))
    } else {
        first_line(text, "incompatible mods found")
            .or_else(|| first_line(text, "exception in thread"))
            .or_else(|| first_line(text, "mod resolution failed"))
    }
    .unwrap_or_else(|| "Minecraft s’est arrêté de façon inattendue".into());
    let severity = if crash_file.is_some() {
        "fatal"
    } else if causes
        .iter()
        .any(|cause| cause.id != "unknown" && cause.id != "server_pack")
    {
        "error"
    } else {
        "warning"
    };

    CrashReport {
        instance_id: instance_id.into(),
        summary,
        severity: severity.into(),
        causes,
        mods: extract_mods(text),
        crash_file,
        log_excerpt: excerpt(text),
        generated_at: Utc::now(),
    }
}

/// Ligne du journal qui signale un échec graphique réel (pilote, contexte, fenêtre) :
/// les journaux de XalVulkan mentionnent « OpenGL » partout (« OpenGL Vendor: … »,
/// « composition OpenGL → Vulkan ») et ne doivent pas déclencher la cause graphique.
fn reports_graphics_failure(text: &str, lower: &str) -> bool {
    const FAILURE_MARKERS: [&str; 5] = ["error", "failed", "unable", "unsupported", "could not"];
    lower.contains("glfw error")
        || lower.contains("failed to create window")
        || lower.contains("pixel format")
        || text.lines().any(|line| {
            let line = line.to_lowercase();
            line.contains("opengl") && FAILURE_MARKERS.iter().any(|marker| line.contains(marker))
        })
}

/// Pack de ressources du serveur en échec : hôte de téléchargement introuvable
/// (`UnknownHostException`) ou `pack.mcmeta` sans `min_format`/`max_format`.
fn reports_server_pack_failure(lower: &str) -> bool {
    (lower.contains("pack metadata") && lower.contains("min_format"))
        || (lower.contains("pack metadata") && lower.contains("couldn't load server/"))
        || (lower.contains("unknownhostexception")
            && (lower.contains("failed to download http") || lower.contains("/packs/")))
}

fn first_line(text: &str, needle: &str) -> Option<String> {
    text.lines()
        .find(|line| line.to_lowercase().contains(needle))
        .map(|line| line.trim().chars().take(220).collect())
}

fn extract_mods(text: &str) -> Vec<String> {
    const STOP_WORDS: &[&str] = &[
        "resolution",
        "resolutionfailed",
        "loading",
        "incompatible",
        "failed",
        "menu",
        "present",
        "version",
    ];
    const PATTERNS: [&str; 2] = [
        r"(?i)mod '[^']*' \(([a-z0-9_.-]{2,40})\)",
        r#"(?i)(?:mod|modid)[\s:'"]+([a-z0-9_.-]{3,40})"#,
    ];
    let mut mods = Vec::new();
    for pattern in PATTERNS {
        let Ok(regex) = Regex::new(pattern) else {
            continue;
        };
        for capture in regex.captures_iter(text) {
            let value = capture[1].to_lowercase();
            if STOP_WORDS.contains(&value.as_str()) || mods.contains(&value) {
                continue;
            }
            mods.push(value);
            if mods.len() >= 10 {
                return mods;
            }
        }
    }
    mods
}

fn excerpt(text: &str) -> String {
    let keywords = [
        "error",
        "exception",
        "caused by",
        "crash",
        "failed",
        "mixin",
        "outofmemory",
    ];
    let mut lines: Vec<&str> = text
        .lines()
        .filter(|line| {
            let lower = line.to_lowercase();
            keywords.iter().any(|keyword| lower.contains(keyword))
        })
        .collect();
    if lines.is_empty() {
        lines = text.lines().collect();
    }
    let start = lines.len().saturating_sub(25);
    lines[start..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::{analyze, newest_crash_report};
    use std::fs;
    use std::time::{Duration, SystemTime};

    #[test]
    fn detects_memory_crash() {
        let report = analyze(
            "instance",
            "java.lang.OutOfMemoryError: Java heap space",
            None,
        );
        assert!(report.causes.iter().any(|cause| cause.id == "memory"));
        assert_eq!(report.severity, "error");
    }

    #[test]
    fn detects_lwjgl_stack_overflow_instead_of_heap_memory() {
        let report = analyze(
            "instance",
            "[XalVulkan] Vulkan indisponible : OutOfMemoryError : Out of stack space.\n\
             java.lang.NullPointerException: Cannot invoke \"String.equals(Object)\" because the return value of \"java.lang.StackTraceElement.getFileName()\" is null",
            None,
        );
        assert!(report.causes.iter().any(|cause| cause.id == "lwjgl_stack"));
        assert!(!report.causes.iter().any(|cause| cause.id == "memory"));
        assert_eq!(report.severity, "error");
    }

    #[test]
    fn detects_missing_dependencies() {
        let report = analyze(
            "instance",
            "Mod 'sodium' requires mod 'fabric-api' which is missing",
            None,
        );
        assert!(report.causes.iter().any(|cause| cause.id == "dependency"));
    }

    #[test]
    fn detects_java_version() {
        let report = analyze(
            "instance",
            "java.lang.UnsupportedClassVersionError: compiled by a more recent version",
            None,
        );
        assert!(report.causes.iter().any(|cause| cause.id == "java"));
    }

    #[test]
    fn detects_jpms_module_conflict() {
        let report = analyze(
            "instance",
            "java.lang.module.ResolutionException: Modules _1._21._1 and minecraft export package net.minecraft.obfuscate to module irons_lib",
            None,
        );
        assert!(report.causes.iter().any(|cause| cause.id == "jpms"));
    }

    #[test]
    fn falls_back_to_unknown_cause() {
        let report = analyze("instance", "Tout va bien", None);
        assert!(report.causes.iter().any(|cause| cause.id == "unknown"));
        assert_eq!(report.severity, "warning");
    }

    #[test]
    fn detects_incompatible_mods_from_fabric() {
        let report = analyze(
            "instance",
            "[stdout] [13:12:59] [main/ERROR]: Incompatible mods found!\n\
             Mod 'Cull Fewer Leaves' (cull-fewer-leaves) 1.1.2 is incompatible with any version of mod 'More Culling' (moreculling), yet a conflicting version is present: 1.6.2!",
            None,
        );
        assert!(report.causes.iter().any(|cause| cause.id == "dependency"));
        assert_eq!(report.severity, "error");
        assert!(report
            .summary
            .to_lowercase()
            .contains("incompatible mods found"));
        assert!(report.mods.contains(&"cull-fewer-leaves".to_string()));
        assert!(report.mods.contains(&"moreculling".to_string()));
        assert!(!report.mods.contains(&"resolution".to_string()));
    }

    #[test]
    fn detects_startup_abort_without_crash_report() {
        let report = analyze(
            "instance",
            "[stdout] [13:14:51] [main/INFO]: Loading Minecraft 1.21.11 with Fabric Loader 0.20.1\n\
             [stdout] [13:14:59] [Render thread/ERROR]: Couldn't load file/XalLauncher-Branding.zip pack metadata\n\
             [stdout] [13:14:59] [Ixeris Event Polling Thread/INFO]: Exiting event polling thread.",
            None,
        );
        assert!(report.causes.iter().any(|cause| cause.id == "startup"));
        assert_eq!(report.severity, "error");
    }

    #[test]
    fn a_completed_startup_is_not_reported_as_aborted() {
        let report = analyze(
            "instance",
            "[stdout] Loading Minecraft 1.21.11 with Fabric Loader 0.20.1\n\
             [stdout] [00:01:47] [Render thread/INFO]: Sound engine started",
            None,
        );
        assert!(!report.causes.iter().any(|cause| cause.id == "startup"));
    }

    #[test]
    fn detects_server_pack_failures_as_warnings() {
        let report = analyze(
            "instance",
            "[stdout] [18:54:11] [Render thread/ERROR]: Couldn't load server/00000000/43dddf94 pack metadata: Pack declares support for version newer than 64, but is missing mandatory fields min_format and max_format\n\
             [stdout] [18:54:21] [Download-5/ERROR]: Failed to download http://tbnk-smp-com:25588/packs/5f4b983d.zip\n\
             Caused by: java.net.UnknownHostException: tbnk-smp-com",
            None,
        );
        assert!(report.causes.iter().any(|cause| cause.id == "server_pack"));
        assert!(!report.causes.iter().any(|cause| cause.id == "graphics"));
        assert_eq!(report.severity, "warning");
    }

    #[test]
    fn xalvulkan_opengl_logs_do_not_trigger_a_graphics_failure() {
        let report = analyze(
            "instance",
            "[stdout] [18:53:59] [Render thread/INFO]: OpenGL Vendor: ATI Technologies Inc.\n\
             [stdout] [18:54:00] [Render thread/INFO]: Rendu V3.2 : composition OpenGL → Vulkan active (flipFrame intercepté)\n\
             [stdout] [18:54:01] [Render thread/INFO]: Sound engine started",
            None,
        );
        assert!(!report.causes.iter().any(|cause| cause.id == "graphics"));
        assert!(report.causes.iter().any(|cause| cause.id == "unknown"));
        assert_eq!(report.severity, "warning");
    }

    #[test]
    fn reports_a_real_opengl_driver_failure() {
        let report = analyze(
            "instance",
            "[stdout] [10:00:00] [Render thread/ERROR]: OpenGL error 1282 while creating context\n\
             [stdout] Loading Minecraft 1.21.11 with Fabric Loader 0.20.1",
            None,
        );
        assert!(report.causes.iter().any(|cause| cause.id == "graphics"));
        assert_eq!(report.severity, "error");
    }

    #[test]
    fn ignores_crash_report_from_a_previous_session() {
        let directory = tempfile::tempdir().unwrap();
        let crash_reports = directory.path().join("crash-reports");
        fs::create_dir_all(&crash_reports).unwrap();
        let crash = crash_reports.join("crash-2026-12-05_00.34.50-client.txt");
        fs::write(&crash, "---- Minecraft Crash Report ----").unwrap();

        let later = SystemTime::now() + Duration::from_secs(3600);
        assert_eq!(newest_crash_report(directory.path(), Some(later)), None);

        let earlier = SystemTime::now() - Duration::from_secs(3600);
        assert_eq!(
            newest_crash_report(directory.path(), Some(earlier)),
            Some(crash.clone())
        );
        assert_eq!(newest_crash_report(directory.path(), None), Some(crash));
    }
}
