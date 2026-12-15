use crate::download::{download_file_with_checksum, valid_checksum, Checksum};
use crate::error::{AppError, Result};
use crate::models::{Instance, Loader, VerifyIssue, VerifyReport};
use crate::store::Store;
use crate::versions::version_json;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use tauri::AppHandle;

struct Target {
    path: PathBuf,
    checksum: Checksum,
    label: String,
}

fn collect_targets(store: &Store, base: &Value) -> Vec<Target> {
    let mut targets = Vec::new();
    let id = base["id"].as_str().unwrap_or_default();
    if let (Some(sha1), false) = (base["downloads"]["client"]["sha1"].as_str(), id.is_empty()) {
        targets.push(Target {
            path: store
                .root()
                .join("versions")
                .join(id)
                .join(format!("{id}.jar")),
            checksum: Checksum::Sha1(sha1.to_string()),
            label: "Jeu Minecraft".into(),
        });
    }
    for library in base["libraries"].as_array().into_iter().flatten() {
        if !crate::launch::rules_allow(library.get("rules").and_then(Value::as_array)) {
            continue;
        }
        let artifact = &library["downloads"]["artifact"];
        if let (Some(path), Some(sha1)) = (artifact["path"].as_str(), artifact["sha1"].as_str()) {
            targets.push(Target {
                path: store.root().join("libraries").join(path),
                checksum: Checksum::Sha1(sha1.to_string()),
                label: library["name"]
                    .as_str()
                    .unwrap_or("Bibliothèque")
                    .to_string(),
            });
        }
    }
    if let (Some(index_id), Some(sha1)) = (
        base["assetIndex"]["id"].as_str(),
        base["assetIndex"]["sha1"].as_str(),
    ) {
        targets.push(Target {
            path: store
                .root()
                .join("assets")
                .join("indexes")
                .join(format!("{index_id}.json")),
            checksum: Checksum::Sha1(sha1.to_string()),
            label: "Index des assets".into(),
        });
    }
    targets
}

fn inspect(store: &Store, base: &Value) -> (usize, Vec<VerifyIssue>, Vec<VerifyIssue>) {
    let targets = collect_targets(store, base);
    let mut missing = Vec::new();
    let mut invalid = Vec::new();
    for target in &targets {
        let file = target.path.to_string_lossy().to_string();
        if !target.path.is_file() {
            missing.push(VerifyIssue {
                file,
                reason: target.label.clone(),
            });
        } else if !valid_checksum(&target.path, Some(&target.checksum)) {
            invalid.push(VerifyIssue {
                file,
                reason: target.label.clone(),
            });
        }
    }
    (targets.len(), missing, invalid)
}

/// Contrôle d'existence des objets d'assets (des milliers de fichiers) sans les hacher.
fn inspect_assets(store: &Store, base: &Value) -> (usize, usize) {
    let Some(id) = base["assetIndex"]["id"].as_str() else {
        return (0, 0);
    };
    let index = store
        .root()
        .join("assets")
        .join("indexes")
        .join(format!("{id}.json"));
    let Ok(content) = fs::read_to_string(index) else {
        return (0, 0);
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&content) else {
        return (0, 0);
    };
    let (mut checked, mut missing) = (0, 0);
    for object in parsed["objects"].as_object().into_iter().flatten() {
        let Some(hash) = object.1["hash"].as_str() else {
            continue;
        };
        if hash.len() < 2 {
            continue;
        }
        checked += 1;
        let path = store
            .root()
            .join("assets")
            .join("objects")
            .join(&hash[..2])
            .join(hash);
        if !path.is_file() {
            missing += 1;
        }
    }
    (checked, missing)
}

fn corrupt_mods(store: &Store, instance_id: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(store.game_dir(instance_id).join("mods")) else {
        return Vec::new();
    };
    let mut corrupt = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let is_jar = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"));
        if !is_jar {
            continue;
        }
        let readable = fs::File::open(&path)
            .ok()
            .and_then(|file| zip::ZipArchive::new(file).ok())
            .is_some();
        if !readable {
            corrupt.push(
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string(),
            );
        }
    }
    corrupt
}

fn report_from_base(store: &Store, instance: &Instance, base: &Value) -> VerifyReport {
    let (checked, missing, invalid) = inspect(store, base);
    let (assets_checked, assets_missing) = inspect_assets(store, base);
    let missing_count = missing.len() + assets_missing;
    let invalid_count = invalid.len();
    let remaining: Vec<VerifyIssue> = missing.into_iter().chain(invalid).collect();
    VerifyReport {
        checked: checked + assets_checked,
        missing: missing_count,
        invalid: invalid_count,
        repaired: 0,
        remaining,
        corrupt_mods: corrupt_mods(store, &instance.id),
    }
}

fn ensure_repairable(state: &crate::AppState, instance: &Instance) -> Result<()> {
    if instance.loader == Loader::Horizon {
        return Err(AppError::coded(
            "horizonUnsupported",
            "La vérification ne s’applique pas aux instances Horizon",
        ));
    }
    if state
        .processes
        .lock()
        .map_err(|_| AppError::new("Verrou du processus invalide"))?
        .contains_key(&instance.id)
    {
        return Err(AppError::coded(
            "instanceRunning",
            "Arrêtez le jeu avant de vérifier cette instance",
        ));
    }
    Ok(())
}

#[tauri::command]
pub async fn verify_instance(
    id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<VerifyReport> {
    let instance = state.store.instance(&id)?;
    ensure_repairable(&state, &instance)?;
    let base = version_json(&state.client, &instance.version_id).await?;
    Ok(report_from_base(&state.store, &instance, &base))
}

#[tauri::command]
pub async fn repair_instance(
    id: String,
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<VerifyReport> {
    let instance = state.store.instance(&id)?;
    ensure_repairable(&state, &instance)?;
    let base = version_json(&state.client, &instance.version_id).await?;
    let before = report_from_base(&state.store, &instance, &base)
        .remaining
        .len();

    let base_id = base["id"].as_str().unwrap_or(&instance.version_id);
    let client = &base["downloads"]["client"];
    if let (Some(url), Some(sha1)) = (client["url"].as_str(), client["sha1"].as_str()) {
        let path = state
            .store
            .root()
            .join("versions")
            .join(base_id)
            .join(format!("{base_id}.jar"));
        download_file_with_checksum(
            &state.client,
            url,
            &path,
            Some(&Checksum::Sha1(sha1.to_string())),
            Some(&app),
            "repair",
            "Jeu Minecraft",
        )
        .await?;
    }
    crate::launch::download_assets(&state.client, &state.store, &base, &app).await?;
    let natives = state
        .store
        .root()
        .join("versions")
        .join(&instance.version_id)
        .join("natives");
    crate::launch::download_libraries(
        &state.client,
        &state.store,
        std::slice::from_ref(&base),
        &natives,
        &app,
    )
    .await?;
    crate::launch::download_logging(&state.client, &state.store, &base).await?;

    let after = report_from_base(&state.store, &instance, &base);
    Ok(VerifyReport {
        repaired: before.saturating_sub(after.remaining.len()),
        ..after
    })
}

#[cfg(test)]
mod tests {
    use super::{collect_targets, inspect, inspect_assets};
    use crate::store::Store;
    use serde_json::json;
    use std::fs;

    fn store() -> (tempfile::TempDir, Store) {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().to_path_buf());
        (directory, store)
    }

    #[test]
    fn collects_client_libraries_and_asset_index() {
        let (_directory, store) = store();
        let base = json!({
            "id": "1.21.1",
            "downloads": { "client": { "sha1": "a".repeat(40) } },
            "libraries": [
                { "name": "org.example:lib:1.0", "downloads": { "artifact": { "path": "org/example/lib/1.0/lib-1.0.jar", "sha1": "b".repeat(40) } } },
                { "name": "only-rules", "rules": [{ "action": "allow", "os": { "name": "osx" } }], "downloads": { "artifact": { "path": "skip.jar", "sha1": "c".repeat(40) } } }
            ],
            "assetIndex": { "id": "17", "sha1": "d".repeat(40) }
        });
        let targets = collect_targets(&store, &base);
        assert_eq!(targets.len(), 3);
        assert!(targets
            .iter()
            .any(|target| target.path.ends_with("1.21.1.jar")));
        assert!(targets
            .iter()
            .any(|target| target.path.ends_with("lib-1.0.jar")));
        assert!(targets
            .iter()
            .any(|target| target.path.ends_with("17.json")));
    }

    #[test]
    fn counts_missing_asset_objects() {
        let (_directory, store) = store();
        let base = json!({ "assetIndex": { "id": "17" } });
        assert_eq!(inspect_assets(&store, &base), (0, 0));
    }

    #[test]
    fn reports_missing_and_corrupted_files() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().to_path_buf());
        let library = store
            .root()
            .join("libraries/org/example/lib/1.0/lib-1.0.jar");
        fs::create_dir_all(library.parent().unwrap()).unwrap();
        fs::write(&library, b"payload").unwrap();
        let base = json!({
            "id": "1.21.1",
            "downloads": { "client": { "sha1": "a".repeat(40) } },
            "libraries": [{ "name": "lib", "downloads": { "artifact": { "path": "org/example/lib/1.0/lib-1.0.jar", "sha1": "b".repeat(40) } } }],
            "assetIndex": { "id": "17", "sha1": "c".repeat(40) }
        });
        let (checked, missing, invalid) = inspect(&store, &base);
        assert_eq!(checked, 3);
        assert_eq!(missing.len(), 2);
        assert_eq!(invalid.len(), 1);
        assert!(invalid[0].file.ends_with("lib-1.0.jar"));
    }
}
