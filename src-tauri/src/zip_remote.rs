//! Lecture ciblée d'une entrée d'une archive ZIP distante via HTTP `Range`.
//!
//! Analyser un modpack ne demande que son manifeste (`manifest.json`,
//! `modrinth.index.json`, `horizon-modpack.toml`). Télécharger l'archive
//! complète (parfois > 200 Mio) pour lire quelques kilo-octets est la cause
//! principale des analyses « impossibles » (taille maximale, délais dépassés,
//! quotas). On lit donc uniquement :
//!   1. la fin du fichier (EOCD) ;
//!   2. le répertoire central ;
//!   3. l'en-tête local + les octets compressés de l'entrée visée.
//!
//! Toute situation non gérée (serveur sans `Range`, ZIP64, méthode de
//! compression inconnue) renvoie [`RemoteOutcome::Unsupported`] : l'appelant
//! retombe alors sur le téléchargement complet, sans régression fonctionnelle.

use futures_util::StreamExt;
use std::io::Read;

const TAIL_BYTES: u64 = 128 * 1024;
const MAX_CENTRAL_DIRECTORY: u64 = 8 * 1024 * 1024;
const EOCD_SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const CENTRAL_SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
const LOCAL_SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];

#[derive(Debug)]
pub enum RemoteOutcome {
    /// Contenu décompressé de l'entrée demandée.
    Found(Vec<u8>),
    /// Archive lisible mais entrée absente (ce n'est pas le bon format).
    MissingEntry,
    /// Entrée trop volumineuse pour être un manifeste.
    TooLarge,
    /// Lecture partielle impossible : retomber sur un téléchargement complet.
    Unsupported,
}

struct Slice {
    body: Vec<u8>,
    total: u64,
}

fn parse_content_range(value: &str) -> Option<u64> {
    // « bytes 0-65535/12345678 » ou « bytes 0-65535/* »
    let (_, range) = value.split_once(' ')?;
    let (_, total) = range.split_once('/')?;
    total.trim().parse::<u64>().ok()
}

async fn read_slice(client: &reqwest::Client, url: &str, range: String, cap: u64) -> Option<Slice> {
    let response = client
        .get(url)
        .header(reqwest::header::RANGE, range)
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .send()
        .await
        .ok()?;
    if response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        return None;
    }
    let total = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(parse_content_range)?;
    if response.content_length().is_some_and(|length| length > cap) {
        return None;
    }
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.ok()?;
        if body.len() as u64 + chunk.len() as u64 > cap {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(Slice { body, total })
}

fn u16_at(data: &[u8], offset: usize) -> Option<u16> {
    data.get(offset..offset + 2)
        .and_then(|slice| slice.try_into().ok())
        .map(u16::from_le_bytes)
}

fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    data.get(offset..offset + 4)
        .and_then(|slice| slice.try_into().ok())
        .map(u32::from_le_bytes)
}

/// Retourne `(entrées, taille du répertoire central, position du répertoire)`.
fn find_end_of_central_directory(tail: &[u8]) -> Option<(u16, u32, u32)> {
    if tail.len() < 22 {
        return None;
    }
    let mut index = tail.len() - 22;
    loop {
        if tail[index..index + 4] == EOCD_SIGNATURE {
            let entries = u16_at(tail, index + 10)?;
            let size = u32_at(tail, index + 12)?;
            let offset = u32_at(tail, index + 16)?;
            let comment = u16_at(tail, index + 20)? as usize;
            if index + 22 + comment <= tail.len() {
                return Some((entries, size, offset));
            }
        }
        if index == 0 {
            return None;
        }
        index -= 1;
    }
}

#[derive(Debug, Clone)]
struct Entry {
    name: String,
    method: u16,
    compressed: u64,
    offset: u64,
}

fn parse_central_directory(directory: &[u8]) -> Option<Vec<Entry>> {
    let mut entries = Vec::new();
    let mut cursor = 0usize;
    while cursor + 46 <= directory.len() {
        if directory[cursor..cursor + 4] != CENTRAL_SIGNATURE {
            break;
        }
        let method = u16_at(directory, cursor + 10)?;
        let compressed = u32_at(directory, cursor + 20)?;
        let name_length = u16_at(directory, cursor + 28)? as usize;
        let extra_length = u16_at(directory, cursor + 30)? as usize;
        let comment_length = u16_at(directory, cursor + 32)? as usize;
        let offset = u32_at(directory, cursor + 42)?;
        if compressed == u32::MAX || offset == u32::MAX {
            // ZIP64 : les tailles réelles sont dans l'extra field.
            return None;
        }
        let start = cursor + 46;
        let end = start + name_length;
        let name = String::from_utf8_lossy(directory.get(start..end)?).into_owned();
        entries.push(Entry {
            name,
            method,
            compressed: compressed as u64,
            offset: offset as u64,
        });
        cursor = end + extra_length + comment_length;
    }
    Some(entries)
}

fn select_entry<'a>(entries: &'a [Entry], candidates: &[&str]) -> Option<&'a Entry> {
    let mut best: Option<(usize, &Entry)> = None;
    for entry in entries {
        for candidate in candidates {
            let matches =
                entry.name == *candidate || entry.name.ends_with(&format!("/{candidate}"));
            if !matches {
                continue;
            }
            let depth = entry.name.matches('/').count();
            if best.as_ref().is_none_or(|(current, _)| depth < *current) {
                best = Some((depth, entry));
            }
        }
    }
    best.map(|(_, entry)| entry)
}

/// Lit une entrée d'une archive ZIP distante, sans la télécharger entièrement.
/// Retourne la taille totale du fichier lorsqu'elle est connue.
///
/// Les plages « suffixe » (`bytes=-N`) sont refusées par certains CDN
/// (Fastly répond `501 Unsupported client range`) : on sonde donc d'abord
/// `bytes=0-0` pour connaître la taille, puis on demande une plage absolue.
pub async fn read_entry(
    client: &reqwest::Client,
    url: &str,
    candidates: &[&str],
    max_entry: u64,
) -> (Option<u64>, RemoteOutcome) {
    let Some(probe) = read_slice(client, url, "bytes=0-0".to_string(), 64).await else {
        return (None, RemoteOutcome::Unsupported);
    };
    let total = probe.total;
    if total < 22 {
        return (Some(total), RemoteOutcome::Unsupported);
    }
    let tail_start = total.saturating_sub(TAIL_BYTES);
    let Some(tail) = read_slice(
        client,
        url,
        format!("bytes={tail_start}-{}", total - 1),
        TAIL_BYTES * 2,
    )
    .await
    else {
        return (Some(total), RemoteOutcome::Unsupported);
    };
    let Some((_, directory_size, directory_offset)) = find_end_of_central_directory(&tail.body)
    else {
        return (Some(total), RemoteOutcome::Unsupported);
    };
    if directory_size as u64 > MAX_CENTRAL_DIRECTORY {
        return (Some(total), RemoteOutcome::Unsupported);
    }
    let tail_start = total.saturating_sub(tail.body.len() as u64);
    let directory = if (directory_offset as u64) < tail_start {
        let start = directory_offset as u64;
        let end = (start + directory_size as u64).min(total).saturating_sub(1);
        match read_slice(
            client,
            url,
            format!("bytes={start}-{end}"),
            MAX_CENTRAL_DIRECTORY,
        )
        .await
        {
            Some(slice) => slice.body,
            None => return (Some(total), RemoteOutcome::Unsupported),
        }
    } else {
        let start = (directory_offset as u64 - tail_start) as usize;
        let end = start + directory_size as usize;
        match tail.body.get(start..end) {
            Some(slice) => slice.to_vec(),
            None => return (Some(total), RemoteOutcome::Unsupported),
        }
    };
    let Some(entries) = parse_central_directory(&directory) else {
        return (Some(total), RemoteOutcome::Unsupported);
    };
    let Some(entry) = select_entry(&entries, candidates) else {
        return (Some(total), RemoteOutcome::MissingEntry);
    };
    if entry.compressed > max_entry {
        return (Some(total), RemoteOutcome::TooLarge);
    }
    if entry.compressed == 0 {
        return (Some(total), RemoteOutcome::Found(Vec::new()));
    }
    let last_header = entry.offset + 29;
    let Some(header) = read_slice(
        client,
        url,
        format!("bytes={}-{last_header}", entry.offset),
        64,
    )
    .await
    else {
        return (Some(total), RemoteOutcome::Unsupported);
    };
    if header.body.len() < 30 || header.body[0..4] != LOCAL_SIGNATURE {
        return (Some(total), RemoteOutcome::Unsupported);
    }
    let Some(name_length) = u16_at(&header.body, 26) else {
        return (Some(total), RemoteOutcome::Unsupported);
    };
    let Some(extra_length) = u16_at(&header.body, 28) else {
        return (Some(total), RemoteOutcome::Unsupported);
    };
    let start = entry.offset + 30 + name_length as u64 + extra_length as u64;
    let end = start + entry.compressed - 1;
    let Some(payload) = read_slice(client, url, format!("bytes={start}-{end}"), max_entry).await
    else {
        return (Some(total), RemoteOutcome::Unsupported);
    };
    match entry.method {
        0 => (Some(total), RemoteOutcome::Found(payload.body)),
        8 => {
            let mut decompressed = Vec::new();
            let mut decoder = flate2::read::DeflateDecoder::new(payload.body.as_slice());
            match decoder
                .by_ref()
                .take(max_entry + 1)
                .read_to_end(&mut decompressed)
            {
                Ok(_) if decompressed.len() as u64 <= max_entry => {
                    (Some(total), RemoteOutcome::Found(decompressed))
                }
                Ok(_) => (Some(total), RemoteOutcome::TooLarge),
                Err(_) => (Some(total), RemoteOutcome::Unsupported),
            }
        }
        _ => (Some(total), RemoteOutcome::Unsupported),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        find_end_of_central_directory, parse_central_directory, parse_content_range, select_entry,
    };
    use std::io::Write;

    #[test]
    fn parses_content_range_totals() {
        assert_eq!(parse_content_range("bytes 0-99/12345678"), Some(12_345_678));
        assert_eq!(parse_content_range("bytes 0-99/*"), None);
        assert_eq!(parse_content_range("invalide"), None);
    }

    #[test]
    fn reads_central_directory_of_generated_archive() {
        let mut buffer = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buffer);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            writer.start_file("overrides/readme.txt", options).unwrap();
            writer.write_all(b"bonjour").unwrap();
            writer.start_file("manifest.json", options).unwrap();
            writer.write_all(br#"{"files":[]}"#).unwrap();
            writer.finish().unwrap();
        }
        let bytes = buffer.into_inner();
        let (_, size, offset) =
            find_end_of_central_directory(&bytes).expect("EOCD introuvable dans l'archive");
        let directory = &bytes[offset as usize..(offset + size) as usize];
        let entries = parse_central_directory(directory).expect("répertoire central invalide");
        assert!(entries.iter().any(|entry| entry.name == "manifest.json"));
        let selected = select_entry(&entries, &["manifest.json"]).expect("entrée absente");
        assert_eq!(selected.name, "manifest.json");
        assert_eq!(selected.method, 8);
        assert!(selected.compressed > 0);
        let nested = select_entry(&entries, &["readme.txt"]).expect("entrée imbriquée absente");
        assert_eq!(nested.name, "overrides/readme.txt");
        assert!(select_entry(&entries, &["absent.json"]).is_none());
    }

    /// Test réseau optionnel : `XAL_NET_TESTS=1 cargo test zip_remote -- --nocapture`.
    /// Vérifie la lecture d'un vrai `.mrpack` (177 Kio) par requêtes `Range`.
    #[tokio::test]
    async fn reads_manifest_of_a_real_mrpack_over_range() {
        if std::env::var("XAL_NET_TESTS").is_err() {
            return;
        }
        let client = crate::http::client().expect("client HTTP");
        let url = "https://cdn.modrinth.com/data/1KVo5zza/versions/2th14sUv/Fabulously.Optimized-v15.0.0-beta.6.mrpack";
        let (total, outcome) =
            super::read_entry(&client, url, &["modrinth.index.json"], 8 * 1024 * 1024).await;
        println!("total={total:?} outcome={outcome:?}");
        match outcome {
            super::RemoteOutcome::Found(bytes) => {
                assert!(bytes.len() > 100, "manifeste trop court");
                let text = String::from_utf8_lossy(&bytes);
                assert!(
                    text.contains("\"files\""),
                    "manifeste inattendu : {text:.120}"
                );
                assert_eq!(total, Some(177_251));
            }
            other => panic!("lecture partielle impossible : {other:?}"),
        }
    }
}
