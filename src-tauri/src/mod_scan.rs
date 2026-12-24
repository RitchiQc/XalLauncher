//! Scan statique de compatibilité Vulkan des jars de mods.
//!
//! Détecte les références OpenGL réelles dans le bytecode (hors mixins) :
//! LWJGL OpenGL, `com.mojang.blaze3d.opengl.*`, `GlStateManager`, `GlDevice`,
//! `GlTexture`, `GlFramebuffer`. Les jars imbriqués sont aussi scannés.

use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::{Cursor, Read, Seek};
use std::path::Path;
use zip::ZipArchive;

const STRONG_PATTERNS: &[&str] = &[
    "org/lwjgl/opengl/",
    "com/mojang/blaze3d/opengl/",
    "GlStateManager",
    "GlDevice",
    "GlTexture",
    "GlFramebuffer",
];
const DEVICE_PATTERNS: &[&str] = &["GlDevice", "GlTexture", "GlFramebuffer"];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModScanResult {
    pub file_name: String,
    pub mod_id: String,
    pub version: String,
    /// `compatible`, `warning`, `incompatible`, `blocked` ou `exception`.
    pub verdict: String,
    pub reason: String,
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ScannedJar {
    pub file_name: String,
    pub mod_id: String,
    pub version: String,
    #[allow(dead_code)]
    pub environment: String,
    pub depends: Vec<String>,
    pub verdict: String,
    pub reason: String,
    pub evidence: Vec<String>,
}

impl ScannedJar {
    pub fn to_result(&self, verdict: String, reason: String) -> ModScanResult {
        ModScanResult {
            file_name: self.file_name.clone(),
            mod_id: self.mod_id.clone(),
            version: self.version.clone(),
            verdict,
            reason,
            evidence: self.evidence.clone(),
        }
    }
}

#[derive(Default)]
struct ScanEvidence {
    classes: HashMap<String, BTreeSet<String>>,
    nested_classes: HashMap<String, BTreeSet<String>>,
}

pub fn scan_mods(game_dir: &Path) -> Vec<ScannedJar> {
    let Ok(entries) = fs::read_dir(game_dir.join("mods")) else {
        return Vec::new();
    };
    let mut files: Vec<(String, std::path::PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            name.to_ascii_lowercase()
                .ends_with(".jar")
                .then_some((name, entry.path()))
        })
        .collect();
    files.sort_by_key(|(name, _)| name.to_ascii_lowercase());
    files
        .into_iter()
        .filter_map(|(name, path)| scan_jar_at(&path, name))
        .collect()
}

pub fn scan_jar_at(path: &Path, file_name: String) -> Option<ScannedJar> {
    let mut archive = ZipArchive::new(fs::File::open(path).ok()?).ok()?;
    let (mod_id, version, environment, depends) = read_metadata(&mut archive)?;
    let mut evidence = ScanEvidence::default();
    if environment != "server" {
        scan_archive(&mut archive, &mut evidence, 0, "", false);
    }
    let (verdict, reason, lines) = verdict(&evidence);
    Some(ScannedJar {
        file_name,
        mod_id,
        version,
        environment,
        depends,
        verdict,
        reason,
        evidence: lines,
    })
}

fn read_metadata<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
) -> Option<(String, String, String, Vec<String>)> {
    let mut raw = String::new();
    archive.by_name("fabric.mod.json").ok()?.read_to_string(&mut raw).ok()?;
    let value: Value = serde_json::from_str(&raw).ok()?;
    let id = value["id"].as_str()?.trim().to_ascii_lowercase();
    if id.is_empty() {
        return None;
    }
    let version = value["version"].as_str().unwrap_or_default().to_string();
    let environment = value["environment"].as_str().unwrap_or("*").to_string();
    let mut depends = Vec::new();
    if let Some(map) = value["depends"].as_object() {
        for key in map.keys() {
            let lower = key.to_ascii_lowercase();
            if !matches!(
                lower.as_str(),
                "minecraft" | "java" | "fabricloader" | "fabric-loader"
            ) {
                depends.push(lower);
            }
        }
    }
    Some((id, version, environment, depends))
}

fn scan_archive<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    evidence: &mut ScanEvidence,
    depth: usize,
    prefix: &str,
    nested: bool,
) {
    let count = archive.len();
    for index in 0..count {
        let Ok(mut entry) = archive.by_index(index) else {
            continue;
        };
        let Ok(raw_name) = entry.name() else {
            continue;
        };
        let name = raw_name.into_owned();
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".class") {
            if is_mixin_class(&name) {
                continue;
            }
            let mut bytes = Vec::new();
            if entry.read_to_end(&mut bytes).is_ok() {
                scan_class(&format!("{prefix}{name}"), &bytes, evidence, nested);
            }
        } else if depth < 3
            && lower.starts_with("meta-inf/jars/")
            && lower.ends_with(".jar")
        {
            let mut bytes = Vec::new();
            if entry.read_to_end(&mut bytes).is_ok() {
                if let Ok(mut nested_zip) = ZipArchive::new(Cursor::new(bytes)) {
                    let nested_prefix = format!("{prefix}{name}!/");
                    scan_archive(&mut nested_zip, evidence, depth + 1, &nested_prefix, true);
                }
            }
        }
    }
}

fn is_mixin_class(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let simple = lower.rsplit('/').next().unwrap_or(&lower);
    simple.contains("mixin")
        || lower.contains("/mixin/")
        || lower.contains("/mixins/")
        || lower.starts_with("mixin/")
}

fn scan_class(name: &str, bytes: &[u8], evidence: &mut ScanEvidence, nested: bool) {
    let mut matched = BTreeSet::new();
    for value in class_constants(bytes) {
        for pattern in STRONG_PATTERNS {
            if value.contains(pattern) {
                matched.insert((*pattern).to_string());
            }
        }
    }
    if !matched.is_empty() {
        if nested {
            evidence.nested_classes.insert(name.to_string(), matched);
        } else {
            evidence.classes.insert(name.to_string(), matched);
        }
    }
}

fn format_evidence(classes: &HashMap<String, BTreeSet<String>>) -> Vec<String> {
    let mut lines: Vec<String> = classes
        .iter()
        .map(|(class, patterns)| {
            format!(
                "{} [{}]",
                class,
                patterns.iter().cloned().collect::<Vec<_>>().join(", ")
            )
        })
        .collect();
    lines.sort();
    if lines.len() > 8 {
        let extra = lines.len() - 8;
        lines.truncate(8);
        lines.push(format!("… +{extra} autres classes"));
    }
    lines
}

fn device_count(classes: &HashMap<String, BTreeSet<String>>) -> usize {
    classes
        .values()
        .filter(|patterns| {
            patterns
                .iter()
                .any(|pattern| DEVICE_PATTERNS.contains(&pattern.as_str()))
        })
        .count()
}

/// Les mixins sont ignorés : un mixin ciblant `GlCommandEncoder` ou
/// `GlStateManager` ne s'applique simplement pas au backend Vulkan, sans casser
/// le mod (ImmediatelyFast, Sodium Extra, Dark Loading Screen...).
/// Une seule classe non-mixin qui référence OpenGL = avertissement, pas blocage.
/// Les jars imbriqués (bibliothèques tierces) ne déclenchent qu'un avertissement,
/// jamais une quarantaine (REI/error-notifier, TRender d'EntityCulling, etc.).
fn verdict(evidence: &ScanEvidence) -> (String, String, Vec<String>) {
    let strong = evidence.classes.len();
    let device = device_count(&evidence.classes);
    if device >= 1 || strong >= 2 {
        return (
            "incompatible".to_string(),
            "Références OpenGL dans le code de rendu".to_string(),
            format_evidence(&evidence.classes),
        );
    }
    if strong == 1 {
        return (
            "warning".to_string(),
            "Une classe référence OpenGL (à vérifier)".to_string(),
            format_evidence(&evidence.classes),
        );
    }
    if !evidence.nested_classes.is_empty() {
        return (
            "warning".to_string(),
            "Références OpenGL dans une bibliothèque imbriquée (à vérifier)".to_string(),
            format_evidence(&evidence.nested_classes),
        );
    }
    ("compatible".to_string(), String::new(), Vec::new())
}

/// Extrait les chaînes UTF-8 du pool de constantes d'un fichier `.class`.
fn class_constants(data: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    if data.len() < 10 || data[0..4] != [0xCA, 0xFE, 0xBA, 0xBE] {
        return out;
    }
    let count = u16::from_be_bytes([data[8], data[9]]) as usize;
    let mut pos = 10usize;
    let mut index = 1usize;
    while index < count {
        if pos >= data.len() {
            break;
        }
        let tag = data[pos];
        pos += 1;
        match tag {
            1 => {
                if pos + 2 > data.len() {
                    break;
                }
                let len = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
                pos += 2;
                if pos + len > data.len() {
                    break;
                }
                out.push(String::from_utf8_lossy(&data[pos..pos + len]).into_owned());
                pos += len;
            }
            3 | 4 | 9 | 10 | 11 | 12 | 17 | 18 => pos += 4,
            5 | 6 => {
                pos += 8;
                index += 1;
            }
            7 | 8 | 16 | 19 | 20 => pos += 2,
            15 => pos += 3,
            _ => break,
        }
        index += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_class(utf8: &str) -> Vec<u8> {
        let mut bytes = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 65];
        bytes.extend_from_slice(&3u16.to_be_bytes());
        bytes.push(1);
        bytes.extend_from_slice(&(utf8.len() as u16).to_be_bytes());
        bytes.extend_from_slice(utf8.as_bytes());
        bytes.push(7);
        bytes.extend_from_slice(&1u16.to_be_bytes());
        bytes
    }

    fn write_jar(path: &Path, classes: &[(&str, Vec<u8>)]) {
        use std::io::Write;
        let file = fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(br#"{"schemaVersion":1,"id":"testmod","version":"1.0.0"}"#)
            .unwrap();
        for (name, bytes) in classes {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn ignores_mixin_classes_and_plain_mods() {
        let directory = tempfile::tempdir().unwrap();
        let jar = directory.path().join("plain.jar");
        write_jar(
            &jar,
            &[
                ("pkg/Plain.class", fake_class("java/lang/Object")),
                (
                    "pkg/MixinGlCommandEncoder.class",
                    fake_class("org/lwjgl/opengl/GL11"),
                ),
            ],
        );
        let scan = scan_jar_at(&jar, "plain.jar".into()).unwrap();
        assert_eq!(scan.verdict, "compatible");
    }

    #[test]
    fn flags_gl_device_reference_in_normal_class() {
        let directory = tempfile::tempdir().unwrap();
        let jar = directory.path().join("gl.jar");
        write_jar(
            &jar,
            &[("pkg/Renderer.class", fake_class("com/mojang/blaze3d/opengl/GlDevice"))],
        );
        let scan = scan_jar_at(&jar, "gl.jar".into()).unwrap();
        assert_eq!(scan.verdict, "incompatible");
        assert_eq!(scan.mod_id, "testmod");
        assert!(scan.evidence.iter().any(|line| line.contains("Renderer")));
    }

    #[test]
    fn nested_gl_library_is_warning_not_incompatible() {
        let directory = tempfile::tempdir().unwrap();
        let jar = directory.path().join("bundled.jar");
        use std::io::Write;
        let mut nested = Vec::new();
        {
            let mut inner = zip::ZipWriter::new(Cursor::new(&mut nested));
            inner
                .start_file("pkg/Scissors.class", zip::write::SimpleFileOptions::default())
                .unwrap();
            inner
                .write_all(&fake_class("org/lwjgl/opengl/GL11"))
                .unwrap();
            inner.finish().unwrap();
        }
        let writer = fs::File::create(&jar).unwrap();
        let mut zip = zip::ZipWriter::new(writer);
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(br#"{"schemaVersion":1,"id":"testmod","version":"1.0.0"}"#)
            .unwrap();
        zip.start_file(
            "META-INF/jars/helper.jar",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(&nested).unwrap();
        zip.finish().unwrap();
        let scan = scan_jar_at(&jar, "bundled.jar".into()).unwrap();
        assert_eq!(scan.verdict, "warning");
        assert!(scan.reason.contains("imbriquée"));
        assert!(scan.evidence.iter().any(|line| line.contains("helper.jar")));
    }

    #[test]
    fn single_gl_reference_is_warning_only() {
        let directory = tempfile::tempdir().unwrap();
        let jar = directory.path().join("warn.jar");
        write_jar(&jar, &[("pkg/Tool.class", fake_class("org/lwjgl/opengl/GL11"))]);
        let scan = scan_jar_at(&jar, "warn.jar".into()).unwrap();
        assert_eq!(scan.verdict, "warning");
    }
}
