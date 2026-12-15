use crate::content_meta::{self, ContentMetadata};
use crate::error::{AppError, Result};
use crate::models::Loader;
use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::AppHandle;

const FOLDERS: [&str; 3] = ["mods", "resourcepacks", "shaderpacks"];
const MAX_PROJECTS: usize = 48;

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

/// Contenus installés depuis Modrinth ou CurseForge qui possèdent encore
/// leurs métadonnées et leur fichier sur le disque.
fn candidates(instance_dir: &Path) -> Vec<Candidate> {
    let mut found = Vec::new();
    for folder in FOLDERS {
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
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<ContentUpdate>> {
    let instance = state.store.instance(&instance_id)?;
    if instance.loader == Loader::Horizon {
        return Ok(Vec::new());
    }
    let mut updates = Vec::new();
    for candidate in candidates(&state.store.instance_dir(&instance_id))
        .into_iter()
        .take(MAX_PROJECTS)
    {
        let provider = candidate.metadata.provider.clone().unwrap_or_default();
        let latest = match provider.as_str() {
            "modrinth" => {
                crate::providers::modrinth::latest_compatible(
                    &state,
                    &instance_id,
                    &candidate.metadata.project_id,
                )
                .await
            }
            "curseforge" => {
                crate::providers::curseforge::latest_compatible(
                    &state,
                    &instance_id,
                    &candidate.metadata.project_id,
                )
                .await
            }
            _ => continue,
        };
        let Ok(Some(latest)) = latest else { continue };
        if latest.id == candidate.metadata.version_id {
            continue;
        }
        updates.push(ContentUpdate {
            folder: candidate.folder,
            file_name: candidate.file_name,
            project_id: candidate.metadata.project_id,
            project_title: candidate.metadata.project_title,
            provider,
            current_version: candidate.metadata.version_id,
            latest_version: latest.id,
            latest_number: latest.version_number,
            icon_url: candidate.metadata.icon_url,
        });
    }
    Ok(updates)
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
    use super::candidates;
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

        let found = candidates(instance);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file_name, "sodium.jar");
        assert_eq!(found[0].folder, "mods");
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
        assert!(candidates(instance).is_empty());
    }
}
