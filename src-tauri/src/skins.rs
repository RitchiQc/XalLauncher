use crate::error::{AppError, Result};
use crate::models::Account;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use std::fs;
use uuid::Uuid;

const MAX_SKIN_BYTES: u64 = 64 * 1024;
const SKIN_ENDPOINT: &str = "https://api.minecraftservices.com/minecraft/profile/skins";
const RESET_ENDPOINT: &str = "https://api.minecraftservices.com/minecraft/profile/skins/active";

/// Mojang n'accepte que les skins 64 × 64 (moderne) ou 64 × 32 (classique).
fn validate_png(bytes: &[u8]) -> Result<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(AppError::coded(
            "skinNotPng",
            "Le fichier n’est pas une image PNG",
        ));
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if !matches!((width, height), (64, 64) | (64, 32)) {
        return Err(AppError::coded(
            "skinDimensions",
            "Un skin doit mesurer 64 × 64 ou 64 × 32 pixels",
        ));
    }
    Ok((width, height))
}

fn multipart_body(boundary: &str, variant: &str, file: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(file.len() + 256);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"variant\"\r\n\r\n{variant}\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"skin.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(file);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

#[tauri::command]
pub async fn upload_skin(
    account_id: String,
    path: String,
    variant: Option<String>,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Account> {
    let variant = match variant.as_deref() {
        Some("slim") => "slim",
        _ => "classic",
    };
    let metadata = fs::metadata(&path).map_err(|_| AppError::new("Fichier de skin introuvable"))?;
    if metadata.len() > MAX_SKIN_BYTES {
        return Err(AppError::coded(
            "skinTooLarge",
            "Le skin dépasse la limite de 64 Ko",
        ));
    }
    let bytes = fs::read(&path)?;
    validate_png(&bytes)?;
    let (_, token) = crate::auth::valid_token(&state, &account_id).await?;
    let boundary = format!("XalBoundary{}", Uuid::new_v4().simple());
    let body = multipart_body(&boundary, variant, &bytes);
    let response = state
        .client
        .post(SKIN_ENDPOINT)
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .header(
            CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(AppError::new(format!(
            "Mojang a refusé ce skin (HTTP {})",
            response.status().as_u16()
        )));
    }
    crate::auth::refresh_account_inner(&state, &account_id).await
}

#[tauri::command]
pub async fn reset_skin(
    account_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Account> {
    let (_, token) = crate::auth::valid_token(&state, &account_id).await?;
    let response = state
        .client
        .delete(RESET_ENDPOINT)
        .bearer_auth(&token)
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(AppError::new(format!(
            "Réinitialisation du skin refusée (HTTP {})",
            response.status().as_u16()
        )));
    }
    crate::auth::refresh_account_inner(&state, &account_id).await
}

#[cfg(test)]
mod tests {
    use super::{multipart_body, validate_png};

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0_u8; 32];
        bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        bytes
    }

    #[test]
    fn accepts_only_supported_skin_sizes() {
        assert_eq!(validate_png(&png(64, 64)).unwrap(), (64, 64));
        assert_eq!(validate_png(&png(64, 32)).unwrap(), (64, 32));
        assert!(validate_png(&png(128, 128)).is_err());
        assert!(validate_png(b"not a png").is_err());
    }

    #[test]
    fn builds_a_multipart_body_with_variant_and_file() {
        let body = multipart_body("BOUNDARY", "slim", b"PNGDATA");
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("name=\"variant\""));
        assert!(text.contains("slim"));
        assert!(text.contains("name=\"file\""));
        assert!(text.contains("PNGDATA"));
        assert!(text.ends_with("--BOUNDARY--\r\n"));
    }
}
