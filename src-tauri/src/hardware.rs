use serde::Serialize;
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareInfo {
    pub cpu: String,
    pub gpu: String,
    pub os: String,
    pub memory_mb: u64,
    pub logical_cores: usize,
    pub recommended_memory_mb: u32,
}

#[cfg(windows)]
fn registry_string(path: &str, name: &str) -> Option<String> {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(path)
        .ok()?
        .get_value::<String, _>(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

/// Mémoire conseillée : RAM totale moins 2 Go de marge, plafonnée à 8 Go
/// (12 Go au-delà de 32 Go de RAM), jamais moins de 2 Go.
pub fn recommended_memory(total_mb: u64) -> u32 {
    if total_mb == 0 {
        return 4096;
    }
    let cap = if total_mb >= 32_768 { 12_288 } else { 8_192 };
    total_mb.saturating_sub(2_048).min(cap).clamp(2_048, 16_384) as u32
}

#[cfg(windows)]
fn detect() -> HardwareInfo {
    const VIDEO_CLASS: &str =
        r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0000";
    const WINDOWS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let product = registry_string(WINDOWS, "ProductName").unwrap_or_else(|| "Windows".into());
    let release = registry_string(WINDOWS, "DisplayVersion")
        .or_else(|| registry_string(WINDOWS, "CurrentBuild"))
        .unwrap_or_default();
    let memory_mb = crate::gc_scan::total_memory_mb().unwrap_or(0);
    HardwareInfo {
        cpu: registry_string(
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "ProcessorNameString",
        )
        .map(|value| value.trim().to_string())
        .unwrap_or_else(|| "Processeur inconnu".into()),
        gpu: registry_string(VIDEO_CLASS, "DriverDesc")
            .unwrap_or_else(|| "Carte graphique inconnue".into()),
        os: if release.is_empty() {
            product
        } else {
            format!("{product} {release}")
        },
        memory_mb,
        logical_cores: std::thread::available_parallelism()
            .map(|value| value.get())
            .unwrap_or(0),
        recommended_memory_mb: recommended_memory(memory_mb),
    }
}

#[cfg(not(windows))]
fn detect() -> HardwareInfo {
    HardwareInfo {
        cpu: "Processeur inconnu".into(),
        gpu: "Carte graphique inconnue".into(),
        os: std::env::consts::OS.into(),
        memory_mb: 0,
        logical_cores: std::thread::available_parallelism()
            .map(|value| value.get())
            .unwrap_or(0),
        recommended_memory_mb: recommended_memory(0),
    }
}

pub fn info() -> HardwareInfo {
    static CACHE: OnceLock<HardwareInfo> = OnceLock::new();
    CACHE.get_or_init(detect).clone()
}

#[tauri::command]
pub fn hardware_info() -> HardwareInfo {
    info()
}

#[cfg(test)]
mod tests {
    use super::recommended_memory;

    #[test]
    fn keeps_headroom_below_the_total_ram() {
        assert_eq!(recommended_memory(0), 4096);
        assert_eq!(recommended_memory(4_096), 2048);
        assert_eq!(recommended_memory(8_192), 6_144);
        assert_eq!(recommended_memory(16_384), 8_192);
        assert_eq!(recommended_memory(32_768), 12_288);
        assert_eq!(recommended_memory(65_536), 12_288);
    }
}
