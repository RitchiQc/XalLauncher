use crate::content_meta::{self, ContentMetadata};
use crate::download::{download_file_with_checksum, Checksum};
use crate::error::{AppError, Result};
use crate::http::ensure_success;
use crate::providers::common;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;

const VERSION_FILES: &str = "https://api.modrinth.com/v2/version_files";
const MAX_HASHES_PER_CALL: usize = 500;

/// Fichier Modrinth dont l'empreinte SHA-1 est identique à celle publiée par
/// CurseForge : c'est le même binaire, son auteur autorise sa distribution ici.
#[derive(Debug, Clone)]
pub(crate) struct ModrinthFile {
    pub project_id: String,
    pub version_id: String,
    pub file_name: String,
    pub url: String,
    pub sha1: String,
}

#[derive(Deserialize)]
struct VersionEntry {
    id: String,
    project_id: String,
    #[serde(default)]
    files: Vec<VersionFileEntry>,
}

#[derive(Deserialize)]
struct VersionFileEntry {
    filename: String,
    url: String,
    #[serde(default)]
    hashes: VersionHashes,
    #[serde(default)]
    primary: bool,
}

#[derive(Deserialize, Default)]
struct VersionHashes {
    #[serde(default)]
    sha1: Option<String>,
}

/// Un nom de fichier exploitable : ni vide, ni traversant, ni absolu.
fn safe_file_name(name: &str) -> Option<&str> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > 255
        || trimmed.contains(['/', '\\'])
        || trimmed.contains("..")
        || trimmed.starts_with('.')
    {
        return None;
    }
    Some(trimmed)
}

fn is_sha1(value: &str) -> bool {
    value.len() == 40 && value.chars().all(|character| character.is_ascii_hexdigit())
}

fn parse_versions(versions: HashMap<String, VersionEntry>) -> HashMap<String, ModrinthFile> {
    let mut resolved = HashMap::new();
    for (hash, version) in versions {
        let Some(entry) = version
            .files
            .iter()
            .find(|file| file.primary)
            .or_else(|| version.files.first())
        else {
            continue;
        };
        let Some(sha1) = entry
            .hashes
            .sha1
            .as_deref()
            .filter(|value| value.eq_ignore_ascii_case(&hash))
        else {
            continue;
        };
        let Some(file_name) = safe_file_name(&entry.filename) else {
            continue;
        };
        if !entry.url.starts_with("https://") {
            continue;
        }
        resolved.insert(
            hash.to_lowercase(),
            ModrinthFile {
                project_id: version.project_id.clone(),
                version_id: version.id.clone(),
                file_name: file_name.to_string(),
                url: entry.url.clone(),
                sha1: sha1.to_lowercase(),
            },
        );
    }
    resolved
}

/// Retrouve les fichiers Modrinth binairement identiques aux empreintes données.
///
/// Un seul appel réseau suffit pour un pack entier (l'API accepte 500 empreintes
/// par requête) ; les empreintes inconnues de Modrinth sont simplement absentes
/// du résultat.
pub(crate) async fn resolve_by_sha1(
    client: &reqwest::Client,
    hashes: &[String],
) -> Result<HashMap<String, ModrinthFile>> {
    let mut unique: Vec<String> = Vec::new();
    for hash in hashes {
        let hash = hash.trim().to_lowercase();
        if is_sha1(&hash) && !unique.contains(&hash) {
            unique.push(hash);
        }
    }
    let mut resolved = HashMap::new();
    for chunk in unique.chunks(MAX_HASHES_PER_CALL) {
        let response = client
            .post(VERSION_FILES)
            .json(&json!({ "hashes": chunk, "algorithm": "sha1" }))
            .send()
            .await?;
        let versions: HashMap<String, VersionEntry> =
            ensure_success(response, "Recherche des mods sur Modrinth")
                .await?
                .json()
                .await?;
        resolved.extend(parse_versions(versions));
    }
    Ok(resolved)
}

/// Installe un fichier récupéré depuis Modrinth dans une instance CurseForge.
pub(crate) async fn install(
    client: &reqwest::Client,
    instance_dir: &Path,
    title: &str,
    folder: &str,
    file: &ModrinthFile,
) -> Result<()> {
    if !matches!(folder, "mods" | "resourcepacks" | "shaderpacks") {
        return Err(AppError::new("Type de contenu non pris en charge"));
    }
    let file_name = safe_file_name(&file.file_name)
        .ok_or_else(|| AppError::new("Nom de fichier Modrinth dangereux"))?;
    let destination = instance_dir.join("game").join(folder).join(file_name);
    download_file_with_checksum(
        client,
        &file.url,
        &destination,
        Some(&Checksum::Sha1(file.sha1.clone())),
        None,
        "modpack",
        title,
    )
    .await?;
    common::remove_previous_versions(
        instance_dir,
        folder,
        "modrinth",
        &file.project_id,
        file_name,
    );
    let metadata = ContentMetadata {
        project_id: file.project_id.clone(),
        project_title: title.to_string(),
        version_id: file.version_id.clone(),
        icon_url: None,
        provider: Some("modrinth".into()),
    };
    content_meta::write(instance_dir, folder, file_name, &metadata)
}

#[cfg(test)]
mod tests {
    use super::{parse_versions, safe_file_name, VersionEntry};
    use std::collections::HashMap;

    const HASH: &str = "4f1c2a1d9b2f7e3c5a6b8d0e1f2a3b4c5d6e7f80";

    fn versions(filename: &str, url: &str, sha1: &str) -> HashMap<String, VersionEntry> {
        let payload = serde_json::json!({
            "id": "version-1",
            "project_id": "structory",
            "files": [{
                "filename": filename,
                "url": url,
                "primary": true,
                "hashes": { "sha1": sha1 }
            }]
        });
        let mut map = HashMap::new();
        map.insert(HASH.to_string(), serde_json::from_value(payload).unwrap());
        map
    }

    #[test]
    fn keeps_only_identical_files() {
        let resolved = parse_versions(versions(
            "structory-1.20.1-1.3.5.jar",
            "https://cdn.modrinth.com/data/structory/versions/1/structory.jar",
            HASH,
        ));
        let file = resolved.get(HASH).unwrap();
        assert_eq!(file.project_id, "structory");
        assert_eq!(file.file_name, "structory-1.20.1-1.3.5.jar");

        let different = parse_versions(versions(
            "structory-1.20.1-1.3.5.jar",
            "https://cdn.modrinth.com/data/structory/versions/1/structory.jar",
            "0000000000000000000000000000000000000000",
        ));
        assert!(different.is_empty());
    }

    #[test]
    fn rejects_unsafe_names_and_hosts() {
        assert!(parse_versions(versions(
            "../evil.jar",
            "https://cdn.modrinth.com/data/structory/versions/1/x.jar",
            HASH
        ))
        .is_empty());
        assert!(parse_versions(versions(
            "ok.jar",
            "http://cdn.modrinth.com/data/structory/versions/1/x.jar",
            HASH
        ))
        .is_empty());
        assert_eq!(safe_file_name(" mod.jar "), Some("mod.jar"));
        assert_eq!(safe_file_name("a/b.jar"), None);
    }
}
