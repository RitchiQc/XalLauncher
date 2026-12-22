use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleState {
    #[serde(default = "default_true")]
    pub performance: bool,
    /// Réglages Performance détectés automatiquement d'après le PC (défaut).
    #[serde(default = "default_true")]
    pub performance_auto: bool,
    #[serde(default)]
    pub performance_jvm: bool,
    #[serde(default)]
    pub performance_priority: bool,
    #[serde(default)]
    pub performance_ecoqos: bool,
    #[serde(default)]
    pub performance_affinity: bool,
    #[serde(default = "default_gc")]
    pub performance_gc: String,
    #[serde(default = "default_true")]
    pub performance_gc_scan: bool,
    #[serde(default)]
    pub auto_backup: bool,
    #[serde(default = "default_true")]
    pub branding: bool,
    #[serde(default = "default_true")]
    pub crash_diagnosis: bool,
}

fn default_true() -> bool {
    true
}

fn default_gc() -> String {
    "auto".into()
}

impl Default for ModuleState {
    fn default() -> Self {
        Self {
            performance: true,
            performance_auto: true,
            performance_jvm: false,
            performance_priority: false,
            performance_ecoqos: false,
            performance_affinity: false,
            performance_gc: default_gc(),
            performance_gc_scan: true,
            auto_backup: false,
            branding: true,
            crash_diagnosis: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub version_id: String,
    pub loader: Loader,
    #[serde(default)]
    pub loader_version: Option<String>,
    pub color: String,
    pub memory_min: u32,
    pub memory_max: u32,
    pub resolution_width: u32,
    pub resolution_height: u32,
    pub fullscreen: bool,
    pub close_on_launch: bool,
    #[serde(default)]
    pub java_path: Option<PathBuf>,
    #[serde(default)]
    pub java_major: Option<u32>,
    #[serde(default)]
    pub jvm_arguments: String,
    #[serde(default)]
    pub server_address: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub icon_file: Option<String>,
    #[serde(default)]
    pub modules: ModuleState,
    /// Moteur graphique demandé pour cette instance (`auto` par défaut).
    #[serde(default)]
    pub graphics_mode: GraphicsMode,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub last_played_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub total_play_seconds: u64,
    /// Profil de pack performance appliqué (`vulkan`, `vulkan-shaders`, …).
    #[serde(default)]
    pub perf_profile: Option<String>,
    /// Mods optionnels du pack performance cochés par l'utilisateur.
    #[serde(default)]
    pub perf_optional: Vec<String>,
    /// Inclure les mods expérimentaux (alpha) du pack performance.
    #[serde(default)]
    pub perf_experimental: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GraphicsMode {
    /// Choisit Vulkan ou OpenGL selon la version de Minecraft et les mods installés.
    #[default]
    Auto,
    Vulkan,
    OpenGl,
}

/// Jeu en cours d’exécution, persisté pour survivre à un redémarrage du launcher.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningGame {
    pub id: String,
    pub pid: u32,
    #[serde(default)]
    pub started_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceInput {
    pub name: String,
    pub version_id: String,
    pub loader: Loader,
    #[serde(default)]
    pub loader_version: Option<String>,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default = "default_min_memory")]
    pub memory_min: u32,
    #[serde(default = "default_memory")]
    pub memory_max: u32,
    #[serde(default = "default_width")]
    pub resolution_width: u32,
    #[serde(default = "default_height")]
    pub resolution_height: u32,
    #[serde(default)]
    pub fullscreen: bool,
    #[serde(default)]
    pub close_on_launch: bool,
    #[serde(default)]
    pub java_path: Option<PathBuf>,
    #[serde(default)]
    pub java_major: Option<u32>,
    #[serde(default)]
    pub jvm_arguments: String,
    #[serde(default)]
    pub server_address: Option<String>,
    #[serde(default)]
    pub modules: ModuleState,
    #[serde(default)]
    pub graphics_mode: GraphicsMode,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Loader {
    #[default]
    Vanilla,
    Fabric,
    Quilt,
    Forge,
    Neoforge,
    Horizon,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftVersion {
    pub id: String,
    pub kind: String,
    pub release_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderVersion {
    pub version: String,
    pub stable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cape {
    pub id: String,
    pub state: String,
    pub url: String,
    #[serde(default)]
    pub alias: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub skin_url: Option<String>,
    #[serde(default)]
    pub skin_variant: Option<String>,
    #[serde(default)]
    pub capes: Vec<Cape>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub language: String,
    pub theme: String,
    pub accent: String,
    pub reduced_motion: bool,
    pub download_concurrency: usize,
    pub discord_enabled: bool,
    #[serde(default)]
    pub discord_show_server: bool,
    /// Session IPC conservée dès le démarrage : Discord ne retient qu'une application
    /// Rich Presence, la première connectée.
    #[serde(default = "default_true")]
    pub discord_hold_session: bool,
    /// Activité « prêt à jouer » hors partie, pour occuper le créneau Discord.
    #[serde(default)]
    pub discord_idle_presence: bool,
    /// Faire reconnaître Minecraft par Discord comme jeu officiel : le jeu est lancé avec
    /// `javaw.exe` et une propriété JVM inerte, ce qui rattache la carte au jeu et la
    /// priorise face aux applications tierces (Medal, CurseForge…).
    #[serde(default = "default_true")]
    pub discord_detect_game: bool,
    pub auto_update: bool,
    #[serde(default)]
    pub show_horizon_official_server: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: "fr".into(),
            theme: "dark".into(),
            accent: "#8b5cf6".into(),
            reduced_motion: false,
            download_concurrency: 8,
            discord_enabled: true,
            discord_show_server: false,
            discord_hold_session: true,
            discord_idle_presence: false,
            discord_detect_game: true,
            auto_update: true,
            show_horizon_official_server: false,
        }
    }
}

pub(crate) fn default_color() -> String {
    "#8b5cf6".into()
}
pub(crate) fn default_min_memory() -> u32 {
    512
}
pub(crate) fn default_memory() -> u32 {
    4096
}
pub(crate) fn default_width() -> u32 {
    1280
}
pub(crate) fn default_height() -> u32 {
    720
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentEntry {
    pub file_name: String,
    pub kind: String,
    pub enabled: bool,
    pub size: u64,
    pub modified_at: DateTime<Utc>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project_title: Option<String>,
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub legacy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectHit {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub follows: u64,
    pub project_type: String,
    pub versions: Vec<String>,
    #[serde(default)]
    pub provider: Option<String>,
    /// L’auteur interdit le téléchargement via l’API CurseForge.
    #[serde(default)]
    pub distribution_blocked: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchFilters {
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub environment: Option<String>,
    #[serde(default)]
    pub open_source: Option<bool>,
    #[serde(default)]
    pub min_downloads: Option<u64>,
    #[serde(default)]
    pub max_downloads: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCategory {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerEntry {
    pub id: String,
    pub name: String,
    pub address: String,
    pub port: u16,
    #[serde(default)]
    pub instance_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    #[serde(flatten)]
    pub server: ServerEntry,
    pub online: bool,
    #[serde(default)]
    pub latency: Option<u64>,
    #[serde(default)]
    pub online_players: Option<u64>,
    #[serde(default)]
    pub max_players: Option<u64>,
    #[serde(default)]
    pub motd: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    pub id: String,
    pub instance_id: String,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub size: u64,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchResult {
    pub pid: u32,
    pub started_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressEvent<'a> {
    pub operation: &'a str,
    pub label: &'a str,
    pub current: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameLog<'a> {
    pub instance_id: &'a str,
    pub line: &'a str,
    pub stream: &'a str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCodeEvent {
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashCause {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashReport {
    pub instance_id: String,
    pub summary: String,
    pub severity: String,
    pub causes: Vec<CrashCause>,
    pub mods: Vec<String>,
    #[serde(default)]
    pub crash_file: Option<String>,
    pub log_excerpt: String,
    pub generated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyIssue {
    pub file: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyReport {
    pub checked: usize,
    pub missing: usize,
    pub invalid: usize,
    pub repaired: usize,
    pub remaining: Vec<VerifyIssue>,
    pub corrupt_mods: Vec<String>,
}
