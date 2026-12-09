use crate::download::{download_file_with_checksum, maven_checksum};
use crate::error::{AppError, Result, ResultExt};
use crate::http::get_json;
use crate::models::{Instance, Loader};
use crate::store::Store;
use crate::versions::{forge_installer_url, neoforge_installer_url, version_json};
use serde_json::Value;
use std::path::Path;
use tauri::AppHandle;

pub async fn prepare(
    client: &reqwest::Client,
    store: &Store,
    instance: &Instance,
    java: &Path,
    app: Option<&AppHandle>,
) -> Result<(String, Value)> {
    let loader_version = instance.loader_version.as_deref().unwrap_or("");
    match instance.loader {
        Loader::Vanilla => Ok((
            instance.version_id.clone(),
            version_json(client, &instance.version_id).await?,
        )),
        Loader::Fabric | Loader::Quilt => {
            let base = if instance.loader == Loader::Fabric {
                "https://meta.fabricmc.net/v2"
            } else {
                "https://meta.quiltmc.org/v3"
            };
            let url = format!(
                "{base}/versions/loader/{}/{loader_version}/profile/json",
                instance.version_id
            );
            let profile: Value = get_json(client, &url).await?;
            let id = profile["id"]
                .as_str()
                .unwrap_or(&instance.version_id)
                .to_string();
            Ok((id, profile))
        }
        Loader::Horizon => Err(AppError::new(
            "Horizon utilise son propre moteur de lancement",
        )),
        Loader::Forge | Loader::Neoforge => {
            if let Ok(id) = find_installed_profile(store, instance) {
                let path = store
                    .root()
                    .join("versions")
                    .join(&id)
                    .join(format!("{id}.json"));
                if let Ok(content) = std::fs::read_to_string(path) {
                    if let Ok(profile) = serde_json::from_str(&content) {
                        return Ok((id, profile));
                    }
                }
            }
            let is_forge = instance.loader == Loader::Forge;
            let url = if is_forge {
                forge_installer_url(loader_version)
            } else {
                neoforge_installer_url(loader_version)
            };
            let installer = store.root().join("cache").join(format!(
                "{}-{loader_version}-installer.jar",
                if is_forge { "forge" } else { "neoforge" }
            ));
            let checksum = maven_checksum(client, &url).await?;
            download_file_with_checksum(
                client,
                &url,
                &installer,
                Some(&checksum),
                app,
                "launch",
                "Installateur du modloader",
            )
            .await?;
            ensure_launcher_profile(store.root())?;
            let work_dir = installer.parent().unwrap_or_else(|| store.root());
            let installer_log = work_dir.join(format!(
                "{}.log",
                installer.file_name().unwrap_or_default().to_string_lossy()
            ));
            let output = tokio::process::Command::new(java)
                .arg("-jar")
                .arg(&installer)
                .arg("--installClient")
                .arg(store.root())
                .current_dir(work_dir)
                .output()
                .await
                .context("Exécution de l’installateur du modloader")?;
            let details = installer_output(&output, &installer_log);
            if !output.status.success() {
                return Err(AppError::new(format!(
                    "L’installateur du modloader a échoué : {details}"
                )));
            }
            let id = find_installed_profile(store, instance)?;
            let path = store
                .root()
                .join("versions")
                .join(&id)
                .join(format!("{id}.json"));
            let profile = serde_json::from_str(&std::fs::read_to_string(path)?)?;
            Ok((id, profile))
        }
    }
}

fn ensure_launcher_profile(root: &Path) -> Result<()> {
    if root.join("launcher_profiles.json").exists()
        || root.join("launcher_profiles_microsoft_store.json").exists()
    {
        return Ok(());
    }
    let profile = serde_json::json!({
        "profiles": {},
        "settings": {},
        "version": 3
    });
    std::fs::write(
        root.join("launcher_profiles.json"),
        serde_json::to_vec_pretty(&profile)?,
    )?;
    Ok(())
}

fn installer_output(output: &std::process::Output, log_path: &Path) -> String {
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    text.push_str(&std::fs::read_to_string(log_path).unwrap_or_default());
    let _ = std::fs::remove_file(log_path);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return "aucune sortie de l’installateur".into();
    }
    let characters: Vec<char> = trimmed.chars().collect();
    let start = characters.len().saturating_sub(1200);
    characters[start..].iter().collect()
}

fn find_installed_profile(store: &Store, instance: &Instance) -> Result<String> {
    let needle = if instance.loader == Loader::Forge {
        "forge"
    } else {
        "neoforge"
    };
    let loader_version = instance.loader_version.as_deref().unwrap_or("");
    let short_version = loader_version
        .strip_prefix(&format!("{}-", instance.version_id))
        .unwrap_or(loader_version);
    let versions = store.root().join("versions");
    let mut candidates = Vec::new();
    for entry in std::fs::read_dir(&versions)?.flatten() {
        let id = entry.file_name().to_string_lossy().to_string();
        if !id.to_lowercase().contains(needle) || !id.contains(short_version) {
            continue;
        }
        let json_path = entry.path().join(format!("{id}.json"));
        if !json_path.is_file() {
            continue;
        }
        if let Ok(content) = std::fs::read_to_string(&json_path) {
            if let Ok(profile) = serde_json::from_str::<Value>(&content) {
                if profile["inheritsFrom"]
                    .as_str()
                    .unwrap_or(&instance.version_id)
                    == instance.version_id
                {
                    let modified = entry
                        .metadata()
                        .and_then(|meta| meta.modified())
                        .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                    candidates.push((modified, id));
                }
            }
        }
    }
    candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.0));
    candidates
        .into_iter()
        .next()
        .map(|(_, id)| id)
        .ok_or_else(|| AppError::new("Le profil installé par le modloader est introuvable"))
}

pub fn maven_path(coordinate: &str) -> Result<String> {
    let (coordinate, extension) = coordinate.split_once('@').unwrap_or((coordinate, "jar"));
    let parts: Vec<&str> = coordinate.split(':').collect();
    if parts.len() < 3 || parts.len() > 4 {
        return Err(AppError::new(format!(
            "Coordonnée Maven invalide : {coordinate}"
        )));
    }
    let group = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let classifier = parts
        .get(3)
        .map(|value| format!("-{value}"))
        .unwrap_or_default();
    Ok(format!(
        "{group}/{artifact}/{version}/{artifact}-{version}{classifier}.{extension}"
    ))
}

#[cfg(test)]
mod tests {
    use super::{ensure_launcher_profile, maven_path};

    #[test]
    fn writes_launcher_profile_when_missing() {
        let directory = tempfile::tempdir().unwrap();
        ensure_launcher_profile(directory.path()).unwrap();
        let content =
            std::fs::read_to_string(directory.path().join("launcher_profiles.json")).unwrap();
        let profile: serde_json::Value = serde_json::from_str(&content).unwrap();
        assert!(profile["profiles"].is_object());
        assert_eq!(profile["version"], 3);
    }

    #[test]
    fn keeps_existing_launcher_profile() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("launcher_profiles.json");
        std::fs::write(&path, "{\"profiles\":{\"keep\":{}}}").unwrap();
        ensure_launcher_profile(directory.path()).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\"profiles\":{\"keep\":{}}}"
        );
    }

    #[test]
    fn accepts_microsoft_store_profile() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(
            directory
                .path()
                .join("launcher_profiles_microsoft_store.json"),
            "{}",
        )
        .unwrap();
        ensure_launcher_profile(directory.path()).unwrap();
        assert!(!directory.path().join("launcher_profiles.json").exists());
    }

    #[test]
    fn converts_maven_coordinates() {
        assert_eq!(
            maven_path("net.fabricmc:fabric-loader:0.16.9").unwrap(),
            "net/fabricmc/fabric-loader/0.16.9/fabric-loader-0.16.9.jar"
        );
        assert_eq!(
            maven_path("org.lwjgl:lwjgl:3.3.3:natives-windows").unwrap(),
            "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar"
        );
        assert_eq!(
            maven_path("com.example:lib:1.0@zip").unwrap(),
            "com/example/lib/1.0/lib-1.0.zip"
        );
        assert!(maven_path("invalid").is_err());
    }
}
