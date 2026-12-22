//! Accès minimal à l'API GitHub pour les releases publiques (mods Xaltar).

use crate::error::{AppError, Result};
use crate::http::ensure_success;
use serde::Serialize;

const API: &str = "https://api.github.com";
const USER_AGENT: &str = crate::http::USER_AGENT;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseAsset {
    pub name: String,
    pub size: u64,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub tag: String,
    pub prerelease: bool,
    pub assets: Vec<ReleaseAsset>,
}

/// `propriétaire/dépôt` avec des caractères sûrs uniquement.
pub fn valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let clean = |value: &str| {
        !value.is_empty()
            && value
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'))
    };
    clean(owner) && clean(name)
}

/// Releases publiées (hors brouillons), de la plus récente à la plus ancienne.
pub async fn releases(client: &reqwest::Client, repo: &str, limit: u8) -> Result<Vec<Release>> {
    if !valid_repo(repo) {
        return Err(AppError::new(format!("Dépôt GitHub invalide : {repo}")));
    }
    let url = format!("{API}/repos/{repo}/releases?per_page={}", limit.clamp(1, 30));
    let response = client
        .get(&url)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .send()
        .await?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(AppError::new(format!("Dépôt GitHub introuvable : {repo}")));
    }
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(AppError::new(format!(
            "GitHub limite les requêtes anonymes pour {repo} : réessayez plus tard"
        )));
    }
    let payload: serde_json::Value = ensure_success(response, "Lecture des releases GitHub")
        .await?
        .json()
        .await?;
    Ok(payload
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["draft"] != true)
        .map(|item| Release {
            tag: item["tag_name"].as_str().unwrap_or_default().to_string(),
            prerelease: item["prerelease"].as_bool().unwrap_or(false),
            assets: item["assets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|asset| {
                    Some(ReleaseAsset {
                        name: asset["name"].as_str()?.to_string(),
                        size: asset["size"].as_u64().unwrap_or(0),
                        url: asset["browser_download_url"].as_str()?.to_string(),
                    })
                })
                .collect(),
        })
        .collect())
}

/// Contenu texte d'un asset (ex. `SHA256SUMS`).
pub async fn asset_text(client: &reqwest::Client, url: &str) -> Result<String> {
    let response = client
        .get(url)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .send()
        .await?;
    Ok(ensure_success(response, "Téléchargement d’un fichier GitHub")
        .await?
        .text()
        .await?)
}

/// Empreinte SHA-256 déclarée pour `file_name` dans un fichier `SHA256SUMS`.
pub fn checksum_from_sums(sums: &str, file_name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, name) = line.split_once(char::is_whitespace)?;
        let name = name.trim().trim_start_matches('*');
        let valid = hash.len() == 64 && hash.chars().all(|character| character.is_ascii_hexdigit());
        (name == file_name && valid).then(|| hash.to_ascii_lowercase())
    })
}

#[cfg(test)]
mod tests {
    use super::{checksum_from_sums, valid_repo};

    #[test]
    fn validates_repository_names() {
        assert!(valid_repo("RitchiQc/XalVulkan"));
        assert!(!valid_repo("RitchiQc"));
        assert!(!valid_repo("RitchiQc/XalVulkan/extra"));
        assert!(!valid_repo("../evil/repo"));
        assert!(!valid_repo("owner/"));
    }

    #[test]
    fn reads_checksums_from_sums_file() {
        let hash = "a".repeat(64);
        let sums = format!("{hash}  xalvulkan-0.11.1+1.21.11.jar\n{}  other.zip\n", "b".repeat(64));
        assert_eq!(
            checksum_from_sums(&sums, "xalvulkan-0.11.1+1.21.11.jar"),
            Some(hash)
        );
        assert_eq!(checksum_from_sums(&sums, "absente.jar"), None);
        assert_eq!(checksum_from_sums("pas une ligne", "x.jar"), None);
    }
}
