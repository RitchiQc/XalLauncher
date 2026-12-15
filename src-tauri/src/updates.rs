use crate::content_meta::{self, ContentMetadata};
use crate::error::{AppError, Result};
use crate::models::Loader;
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::AppHandle;

const FOLDERS: [&str; 3] = ["mods", "resourcepacks", "shaderpacks"];
const MAX_PROJECTS: usize = 48;
/// Requêtes simultanées vers les fournisseurs : évite de saturer Modrinth et
/// CurseForge tout en gardant une vérification rapide sur les gros modpacks.
const CONCURRENCY: usize = 6;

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

/// Contenus installés depuis Modrinth ou CurseForge qui possèdent encore
/// leurs métadonnées et leur fichier sur le disque.
fn candidates(instance_dir: &Path, folders: &[&str]) -> Vec<Candidate> {
    let mut found = Vec::new();
    for folder in folders {
        let folder = *folder;
        let game_dir = instance_dir.join("game").join(folder);
        for (file_name, metadata) in content_meta::entries(instance_dir, folder) {
            if !content_meta::exists(instance_dir, folder, &file_name) {
                continue;
            }
            // Un contenu désactivé ne doit pas être mis à jour : l'installation
            // créerait un doublon actif à côté du fichier `.disabled`.
            if game_dir.join(format!("{file_name}.disabled")).is_file() {
                continue;
            }
            let provider = metadata.provider.as_deref().unwrap_or_default();
            if !matches!(provider, "modrinth" | "curseforge") {
                continue;
            }
            if metadata.project_id.trim().is_empty() || metadata.version_id.trim().is_empty() {
                continue;
            }
            found.push(Candidate {
                folder: folder.to_string(),
                file_name,
                metadata,
            });
        }
    }
    found
}

#[tauri::command]
pub async fn check_content_updates(
    instance_id: String,
    kind: Option<String>,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<ContentUpdate>> {
    let instance = state.store.instance(&instance_id)?;
    if instance.loader == Loader::Horizon {
        return Ok(Vec::new());
    }
    let folders = folders_for_kind(kind.as_deref());
    let found: Vec<Candidate> = candidates(&state.store.instance_dir(&instance_id), &folders)
        .into_iter()
        .take(MAX_PROJECTS)
        .collect();
    let mut updates = Vec::new();
    for chunk in found.chunks(CONCURRENCY) {
        let pending = chunk
            .iter()
            .map(|candidate| pending_update(&state, &instance_id, candidate));
        updates.extend(join_all(pending).await.into_iter().flatten());
    }
    updates.sort_by(|left, right| left.file_name.cmp(&right.file_name));
    Ok(updates)
}

/// Dernière version compatible d'un contenu, uniquement si elle diffère de
/// celle qui est installée.
async fn pending_update(
    state: &crate::AppState,
    instance_id: &str,
    candidate: &Candidate,
) -> Option<ContentUpdate> {
    let provider = candidate.metadata.provider.clone().unwrap_or_default();
    let latest = match provider.as_str() {
        "modrinth" => {
            crate::providers::modrinth::latest_compatible(
                state,
                instance_id,
                &candidate.metadata.project_id,
            )
            .await
        }
        "curseforge" => {
            crate::providers::curseforge::latest_compatible(
                state,
                instance_id,
                &candidate.metadata.project_id,
            )
            .await
        }
        _ => return None,
    };
    let latest = latest.ok().flatten()?;
    if latest.id == candidate.metadata.version_id {
        return None;
    }
    Some(ContentUpdate {
        folder: candidate.folder.clone(),
        file_name: candidate.file_name.clone(),
        project_id: candidate.metadata.project_id.clone(),
        project_title: candidate.metadata.project_title.clone(),
        provider,
        current_version: candidate.metadata.version_id.clone(),
        latest_version: latest.id,
        latest_number: latest.version_number,
        icon_url: candidate.metadata.icon_url.clone(),
    })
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
    use super::{candidates, folders_for_kind};
    use crate::content_meta::{write, ContentMetadata};
    use std::fs;

    fn metadata(project_id: &str, provider: Option<&str>) -> ContentMetadata {
        ContentMetadata {
            project_id: project_id.into(),
            project_title: "Project".into(),
            version_id: "abc".into(),
            icon_url: None,
            provider: provider.map(str::to_string),
        }
    }

    #[test]
    fn keeps_only_tracked_content_with_a_file() {
        let directory = tempfile::tempdir().unwrap();
        let instance = directory.path();
        let mods = instance.join("game/mods");
        fs::create_dir_all(&mods).unwrap();
        fs::write(mods.join("sodium.jar"), b"jar").unwrap();
        fs::write(mods.join("manual.jar"), b"jar").unwrap();
        write(
            instance,
            "mods",
            "sodium.jar",
            &metadata("sodium", Some("modrinth")),
        )
        .unwrap();
        write(instance, "mods", "manual.jar", &metadata("manual", None)).unwrap();
        write(
            instance,
            "mods",
            "gone.jar",
            &metadata("gone", Some("curseforge")),
        )
        .unwrap();

        let found = candidates(instance, &["mods"]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file_name, "sodium.jar");
        assert_eq!(found[0].folder, "mods");
    }

    #[test]
    fn limits_the_section_to_its_own_folder() {
        let directory = tempfile::tempdir().unwrap();
        let instance = directory.path();
        for folder in ["game/mods", "game/resourcepacks", "game/shaderpacks"] {
            fs::create_dir_all(instance.join(folder)).unwrap();
        }
        fs::write(instance.join("game/mods/sodium.jar"), b"jar").unwrap();
        fs::write(instance.join("game/resourcepacks/pack.zip"), b"zip").unwrap();
        fs::write(instance.join("game/shaderpacks/shader.zip"), b"zip").unwrap();
        write(
            instance,
            "mods",
            "sodium.jar",
            &metadata("sodium", Some("modrinth")),
        )
        .unwrap();
        write(
            instance,
            "resourcepacks",
            "pack.zip",
            &metadata("pack", Some("modrinth")),
        )
        .unwrap();
        write(
            instance,
            "shaderpacks",
            "shader.zip",
            &metadata("shader", Some("modrinth")),
        )
        .unwrap();

        let mods = candidates(instance, &folders_for_kind(Some("mod")));
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].folder, "mods");
        let shaders = candidates(instance, &folders_for_kind(Some("shader")));
        assert_eq!(shaders.len(), 1);
        assert_eq!(shaders[0].folder, "shaderpacks");
        assert_eq!(candidates(instance, &folders_for_kind(None)).len(), 3);
    }

    #[test]
    fn skips_disabled_content_to_avoid_duplicates() {
        let directory = tempfile::tempdir().unwrap();
        let instance = directory.path();
        let mods = instance.join("game/mods");
        fs::create_dir_all(&mods).unwrap();
        fs::write(mods.join("sodium.jar.disabled"), b"jar").unwrap();
        write(
            instance,
            "mods",
            "sodium.jar.disabled",
            &metadata("sodium", Some("modrinth")),
        )
        .unwrap();
        assert!(candidates(instance, &["mods"]).is_empty());
    }
}
