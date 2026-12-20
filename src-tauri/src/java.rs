use crate::download::{download_file_with_checksum, sha256_file, Checksum};
use crate::error::{AppError, Result, ResultExt};
use crate::http::get_json;
use crate::models::ProgressEvent;
use crate::store::Store;
use serde::Deserialize;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

#[derive(Deserialize)]
struct AdoptiumAsset {
    binary: AdoptiumBinary,
}

#[derive(Deserialize)]
struct AdoptiumBinary {
    package: AdoptiumPackage,
}

#[derive(Deserialize)]
struct AdoptiumPackage {
    checksum: String,
    link: String,
}

async fn java_package(
    client: &reqwest::Client,
    major: u64,
    os: &str,
    arch: &str,
    image_type: &str,
) -> Result<AdoptiumPackage> {
    let url = format!(
        "https://api.adoptium.net/v3/assets/latest/{major}/hotspot?architecture={arch}&image_type={image_type}&os={os}&vendor=eclipse"
    );
    let assets: Vec<AdoptiumAsset> = get_json(client, &url).await?;
    assets
        .into_iter()
        .next()
        .map(|asset| asset.binary.package)
        .ok_or_else(|| AppError::new(format!("Aucun runtime Temurin {image_type} disponible")))
}

async fn download_java(
    client: &reqwest::Client,
    archive: &Path,
    major: u64,
    os: &str,
    arch: &str,
    app: Option<&AppHandle>,
) -> Result<()> {
    let mut last_error = "Aucun runtime Java disponible".to_string();
    for image_type in ["jre", "jdk"] {
        let result = async {
            let package = java_package(client, major, os, arch, image_type).await?;
            let checksum = Checksum::Sha256(package.checksum);
            download_file_with_checksum(
                client,
                &package.link,
                archive,
                Some(&checksum),
                app,
                "launch",
                "Runtime Java Temurin",
            )
            .await
        }
        .await;
        match result {
            Ok(()) => return Ok(()),
            Err(error) => {
                last_error = error.to_string();
                let _ = fs::remove_file(archive);
            }
        }
    }
    Err(AppError::new(format!(
        "Impossible de télécharger Java {major} : {last_error}"
    )))
}

async fn download_jdk(
    client: &reqwest::Client,
    archive: &Path,
    major: u64,
    os: &str,
    arch: &str,
    app: Option<&AppHandle>,
) -> Result<()> {
    let package = java_package(client, major, os, arch, "jdk").await?;
    let checksum = Checksum::Sha256(package.checksum);
    download_file_with_checksum(
        client,
        &package.link,
        archive,
        Some(&checksum),
        app,
        "launch",
        "JDK Temurin pour Horizon",
    )
    .await
}

fn java_executable(home: &Path) -> PathBuf {
    home.join("bin")
        .join(if cfg!(windows) { "java.exe" } else { "java" })
}

/// Exécutable utilisé pour lancer le jeu. Sous Windows, `javaw.exe` (même JVM, sans
/// console) est préféré à `java.exe` : c'est le nom de processus que Discord surveille
/// pour reconnaître Minecraft comme jeu officiel. Les diagnostics (`hang.rs`) continuent
/// d'utiliser `java.exe`.
pub fn game_executable(java: &Path) -> PathBuf {
    let console_java = java
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("java.exe"));
    if !cfg!(windows) || !console_java {
        return java.to_path_buf();
    }
    let windowed = java.with_file_name("javaw.exe");
    if windowed.is_file() {
        windowed
    } else {
        java.to_path_buf()
    }
}

fn jdk_executable(home: &Path) -> PathBuf {
    home.join("bin")
        .join(if cfg!(windows) { "javac.exe" } else { "javac" })
}

fn jdk_fingerprint(home: &Path) -> Result<String> {
    Ok(format!(
        "{}:{}",
        sha256_file(&java_executable(home))?,
        sha256_file(&jdk_executable(home))?
    ))
}

fn find_jdk_home(directory: &Path, depth: usize) -> Option<PathBuf> {
    if java_executable(directory).is_file() && jdk_executable(directory).is_file() {
        return Some(directory.to_path_buf());
    }
    if depth == 0 {
        return None;
    }
    for entry in fs::read_dir(directory).ok()?.flatten() {
        if entry.file_type().ok()?.is_dir() {
            if let Some(path) = find_jdk_home(&entry.path(), depth - 1) {
                return Some(path);
            }
        }
    }
    None
}

fn find_java(directory: &Path, depth: usize) -> Option<PathBuf> {
    let direct = java_executable(directory);
    if direct.is_file() {
        return Some(direct);
    }
    if depth == 0 {
        return None;
    }
    for entry in fs::read_dir(directory).ok()?.flatten() {
        if entry.file_type().ok()?.is_dir() {
            if let Some(path) = find_java(&entry.path(), depth - 1) {
                return Some(path);
            }
        }
    }
    None
}

pub async fn ensure_java(
    client: &reqwest::Client,
    store: &Store,
    major: u64,
    app: Option<&AppHandle>,
) -> Result<PathBuf> {
    let runtime_root = store.root().join("runtimes");
    let destination = runtime_root.join(major.to_string());
    let fingerprint = runtime_root.join(format!("{major}.sha256"));
    if let Some(java) = find_java(&destination, 3) {
        let trusted = fs::read_to_string(&fingerprint)
            .ok()
            .and_then(|expected| {
                sha256_file(&java)
                    .ok()
                    .map(|actual| expected.trim().eq_ignore_ascii_case(&actual))
            })
            .unwrap_or(false);
        if trusted {
            return Ok(java);
        }
        let _ = fs::remove_dir_all(&destination);
        let _ = fs::remove_file(&fingerprint);
    }
    if let Some(app) = app {
        let _ = app.emit(
            "download-progress",
            ProgressEvent {
                operation: "launch",
                label: "Installation du runtime Java",
                current: 0,
                total: 1,
            },
        );
    }
    fs::create_dir_all(&runtime_root)?;
    let archive = store
        .root()
        .join("cache")
        .join(format!("temurin-{major}.zip"));
    let (os, arch) = if cfg!(windows) {
        ("windows", "x64")
    } else if cfg!(target_os = "macos") {
        ("mac", "x64")
    } else {
        ("linux", "x64")
    };
    download_java(client, &archive, major, os, arch, app).await?;

    let temporary = runtime_root.join(format!(".install-{major}"));
    if temporary.exists() {
        fs::remove_dir_all(&temporary)?;
    }
    fs::create_dir_all(&temporary)?;
    let extraction = extract_zip(&archive, &temporary);
    if let Err(error) = extraction {
        let _ = fs::remove_file(&archive);
        let _ = fs::remove_dir_all(&temporary);
        return Err(error);
    }
    let java = find_java(&temporary, 4)
        .ok_or_else(|| AppError::new("L’archive Java ne contient pas d’exécutable"))?;
    let home = java
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| AppError::new("Installation Java invalide"))?;
    if destination.exists() {
        fs::remove_dir_all(&destination)?;
    }
    fs::rename(home, &destination).context("Finalisation de l’installation Java")?;
    let _ = fs::remove_dir_all(&temporary);
    let java = java_executable(&destination);
    fs::write(&fingerprint, sha256_file(&java)?)?;
    Ok(java)
}

pub async fn ensure_jdk(
    client: &reqwest::Client,
    store: &Store,
    major: u64,
    app: Option<&AppHandle>,
) -> Result<PathBuf> {
    let runtime_root = store.root().join("runtimes");
    let destination = runtime_root.join(format!("jdk-{major}"));
    let fingerprint = runtime_root.join(format!("jdk-{major}.sha256"));
    if let Some(home) = find_jdk_home(&destination, 3) {
        let trusted = fs::read_to_string(&fingerprint)
            .ok()
            .and_then(|expected| {
                jdk_fingerprint(&home)
                    .ok()
                    .map(|actual| expected.trim().eq_ignore_ascii_case(&actual))
            })
            .unwrap_or(false);
        if trusted {
            return Ok(home);
        }
        let _ = fs::remove_dir_all(&destination);
        let _ = fs::remove_file(&fingerprint);
    }
    if let Some(app) = app {
        let _ = app.emit(
            "download-progress",
            ProgressEvent {
                operation: "launch",
                label: "Installation du JDK Temurin",
                current: 0,
                total: 1,
            },
        );
    }
    fs::create_dir_all(&runtime_root)?;
    let archive = store
        .root()
        .join("cache")
        .join(format!("temurin-jdk-{major}.zip"));
    let (os, arch) = if cfg!(windows) {
        ("windows", "x64")
    } else if cfg!(target_os = "macos") {
        ("mac", "x64")
    } else {
        ("linux", "x64")
    };
    download_jdk(client, &archive, major, os, arch, app).await?;

    let temporary = runtime_root.join(format!(".install-jdk-{major}"));
    if temporary.exists() {
        fs::remove_dir_all(&temporary)?;
    }
    fs::create_dir_all(&temporary)?;
    let extraction = extract_zip(&archive, &temporary);
    if let Err(error) = extraction {
        let _ = fs::remove_file(&archive);
        let _ = fs::remove_dir_all(&temporary);
        return Err(error);
    }
    let home = find_jdk_home(&temporary, 4)
        .ok_or_else(|| AppError::new("L’archive JDK ne contient pas javac"))?;
    if destination.exists() {
        fs::remove_dir_all(&destination)?;
    }
    fs::rename(&home, &destination).context("Finalisation de l’installation du JDK")?;
    let _ = fs::remove_dir_all(&temporary);
    fs::write(&fingerprint, jdk_fingerprint(&destination)?)?;
    Ok(destination)
}

fn extract_zip(archive: &Path, destination: &Path) -> Result<()> {
    let file = fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        let relative = entry
            .enclosed_name()
            .ok_or_else(|| AppError::new("Chemin dangereux dans l’archive Java"))?
            .to_path_buf();
        let target = destination.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = fs::File::create(&target)?;
        io::copy(&mut entry, &mut output)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::game_executable;
    use std::fs;
    use std::path::Path;

    #[test]
    fn prefers_the_windowed_jvm_next_to_java_on_windows() {
        let directory = tempfile::tempdir().unwrap();
        let bin = directory.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let java = bin.join("java.exe");
        fs::write(&java, b"").unwrap();
        // Sans javaw.exe voisin, java.exe est conservé.
        assert_eq!(game_executable(&java), java);
        let javaw = bin.join("javaw.exe");
        fs::write(&javaw, b"").unwrap();
        if cfg!(windows) {
            assert_eq!(game_executable(&java), javaw);
            // Un chemin déjà en javaw.exe reste inchangé.
            assert_eq!(game_executable(&javaw), javaw);
        } else {
            assert_eq!(game_executable(&java), java);
        }
    }

    #[test]
    fn keeps_custom_java_names_untouched() {
        let custom = Path::new("/opt/jdk/bin/java");
        assert_eq!(game_executable(custom), custom);
    }
}

