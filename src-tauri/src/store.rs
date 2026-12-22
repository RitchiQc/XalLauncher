use crate::error::{AppError, Result, ResultExt};
use crate::models::{Account, AppSettings, BackupEntry, Instance, RunningGame, ServerEntry};
use chrono::Utc;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new() -> Result<Self> {
        let root = crate::storage::resolve_data_root()?;
        for path in [
            root.clone(),
            root.join("instances"),
            root.join("versions"),
            root.join("libraries"),
            root.join("assets"),
            root.join("runtimes"),
            root.join("cache"),
            root.join("logs"),
            root.join("backups"),
        ] {
            fs::create_dir_all(path)?;
        }
        Ok(Self { root })
    }

    /// Migration douce : l'ancien défaut (`g1`) devient le mode automatique du GC.
    pub fn migrate_gc_default(&self) {
        let Ok(mut instances) = self.instances() else {
            return;
        };
        let mut changed = false;
        for instance in &mut instances {
            if instance.modules.performance_gc.trim().eq_ignore_ascii_case("g1") {
                instance.modules.performance_gc = "auto".into();
                changed = true;
            }
        }
        if changed {
            if let Err(error) = self.save_instances(&instances) {
                tracing::warn!("Migration GC automatique ignorée : {error}");
            }
        }
    }

    /// Migration douce : le module Performance passe en mode automatique par défaut
    /// (détection matérielle), une seule fois pour ne pas réactiver un module coupé exprès.
    pub fn migrate_performance_auto(&self) {
        let marker = self.root.join(".performance-auto-v1");
        if marker.exists() {
            return;
        }
        if let Ok(mut instances) = self.instances() {
            let mut changed = false;
            for instance in &mut instances {
                if !instance.modules.performance || !instance.modules.performance_auto {
                    instance.modules.performance = true;
                    instance.modules.performance_auto = true;
                    changed = true;
                }
            }
            if changed {
                if let Err(error) = self.save_instances(&instances) {
                    tracing::warn!("Migration Performance automatique ignorée : {error}");
                    return;
                }
            }
        }
        let _ = fs::write(&marker, "1");
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    #[cfg(test)]
    pub(crate) fn at(root: PathBuf) -> Self {
        Self { root }
    }
    pub fn instance_dir(&self, id: &str) -> PathBuf {
        self.root.join("instances").join(id)
    }
    pub fn game_dir(&self, id: &str) -> PathBuf {
        self.instance_dir(id).join("game")
    }
    pub fn backups_dir(&self) -> PathBuf {
        self.root.join("backups")
    }

    fn read<T: DeserializeOwned>(&self, name: &str, default: T) -> Result<T> {
        let path = self.root.join(name);
        if !path.exists() {
            return Ok(default);
        }
        let content =
            fs::read_to_string(&path).context(format!("Lecture de {}", path.display()))?;
        serde_json::from_str(&content).context(format!("Format invalide dans {}", path.display()))
    }

    fn write<T: Serialize + ?Sized>(&self, name: &str, value: &T) -> Result<()> {
        let path = self.root.join(name);
        let content = serde_json::to_vec_pretty(value)?;
        let parent = path
            .parent()
            .ok_or_else(|| AppError::new("Dossier de stockage invalide"))?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(&content)?;
        temp.persist(&path).map_err(|error| {
            AppError::new(format!(
                "Remplacement de {} : {}",
                path.display(),
                error.error
            ))
        })?;
        Ok(())
    }

    pub fn settings(&self) -> Result<AppSettings> {
        self.read("settings.json", AppSettings::default())
    }
    pub fn save_settings(&self, value: &AppSettings) -> Result<()> {
        self.write("settings.json", value)
    }
    pub fn accounts(&self) -> Result<Vec<Account>> {
        self.read("accounts.json", Vec::new())
    }
    pub fn save_accounts(&self, value: &[Account]) -> Result<()> {
        self.write("accounts.json", value)
    }
    pub fn instances(&self) -> Result<Vec<Instance>> {
        let mut instances: Vec<Instance> = self.read("instances.json", Vec::new())?;
        instances.sort_by(|a, b| {
            b.last_played_at
                .cmp(&a.last_played_at)
                .then(a.name.cmp(&b.name))
        });
        Ok(instances)
    }
    pub fn save_instances(&self, value: &[Instance]) -> Result<()> {
        self.write("instances.json", value)
    }
    pub fn instance(&self, id: &str) -> Result<Instance> {
        self.instances()?
            .into_iter()
            .find(|item| item.id == id)
            .ok_or_else(|| AppError::coded("instanceNotFound", "Instance introuvable"))
    }
    pub fn servers(&self) -> Result<Vec<ServerEntry>> {
        self.read("servers.json", Vec::new())
    }
    pub fn save_servers(&self, value: &[ServerEntry]) -> Result<()> {
        self.write("servers.json", value)
    }
    pub fn backups(&self) -> Result<Vec<BackupEntry>> {
        self.read("backups.json", Vec::new())
    }
    pub fn save_backups(&self, value: &[BackupEntry]) -> Result<()> {
        self.write("backups.json", value)
    }
    pub fn running(&self) -> Result<Vec<RunningGame>> {
        self.read("running.json", Vec::new())
    }
    pub fn save_running(&self, value: &[RunningGame]) -> Result<()> {
        self.write("running.json", value)
    }
    pub fn add_running(&self, id: &str, pid: u32) {
        let mut entries = self.running().unwrap_or_default();
        entries.retain(|entry| entry.id != id);
        entries.push(RunningGame {
            id: id.to_string(),
            pid,
            started_at: Some(Utc::now()),
        });
        let _ = self.save_running(&entries);
    }
    pub fn remove_running(&self, id: &str) {
        let mut entries = self.running().unwrap_or_default();
        let before = entries.len();
        entries.retain(|entry| entry.id != id);
        if entries.len() != before {
            let _ = self.save_running(&entries);
        }
    }
}

#[cfg(test)]
impl Store {
    pub(crate) fn temporary(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }
}

#[tauri::command]
pub fn get_settings(state: tauri::State<'_, crate::AppState>) -> Result<AppSettings> {
    state.store.settings()
}

#[tauri::command]
pub fn update_settings(
    settings: AppSettings,
    state: tauri::State<'_, crate::AppState>,
) -> Result<AppSettings> {
    if settings.download_concurrency == 0 || settings.download_concurrency > 32 {
        return Err(AppError::new(
            "Le nombre de téléchargements simultanés doit être entre 1 et 32",
        ));
    }
    if !matches!(settings.theme.as_str(), "dark" | "light" | "space")
        || !matches!(settings.language.as_str(), "fr" | "en")
    {
        return Err(AppError::new("Paramètres d’apparence invalides"));
    }
    state.store.save_settings(&settings)?;
    if settings.discord_enabled {
        // Réactive la session IPC immédiatement (Medal et consorts reprennent la main
        // dès que la nôtre est fermée).
        state.discord.bootstrap();
    } else {
        state.discord.shutdown();
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::Store;
    use crate::models::AppSettings;

    #[test]
    fn enables_the_discord_session_for_existing_settings() {
        // Les `settings.json` écrits avant l'option ne contiennent pas les nouveaux champs.
        let settings: AppSettings = serde_json::from_str(
            r##"{"language":"fr","theme":"dark","accent":"#8b5cf6","reducedMotion":false,"downloadConcurrency":8,"discordEnabled":true,"autoUpdate":true}"##,
        )
        .unwrap();
        assert!(settings.discord_hold_session);
        assert!(!settings.discord_idle_presence);
        assert!(settings.discord_detect_game);
    }

    #[test]
    fn replaces_existing_settings() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store {
            root: directory.path().to_path_buf(),
        };
        let mut settings = AppSettings::default();
        store.save_settings(&settings).unwrap();
        settings.download_concurrency = 12;
        store.save_settings(&settings).unwrap();
        assert_eq!(store.settings().unwrap().download_concurrency, 12);
    }

    #[test]
    fn migrates_legacy_g1_to_auto() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store {
            root: directory.path().to_path_buf(),
        };
        let raw = r##"[{"id":"i","name":"n","versionId":"1.21.11","loader":"fabric","color":"#ffffff","memoryMin":512,"memoryMax":4096,"resolutionWidth":1280,"resolutionHeight":720,"fullscreen":false,"closeOnLaunch":false,"createdAt":"2026-01-01T00:00:00Z","modules":{"performanceGc":"g1"}},{"id":"j","name":"m","versionId":"1.21.11","loader":"fabric","color":"#ffffff","memoryMin":512,"memoryMax":4096,"resolutionWidth":1280,"resolutionHeight":720,"fullscreen":false,"closeOnLaunch":false,"createdAt":"2026-01-01T00:00:00Z","modules":{"performanceGc":"zgc"}}]"##;
        std::fs::write(directory.path().join("instances.json"), raw).unwrap();
        store.migrate_gc_default();
        let instances = store.instances().unwrap();
        let migrated = instances.iter().find(|item| item.id == "i").unwrap();
        assert_eq!(migrated.modules.performance_gc, "auto");
        let explicit = instances.iter().find(|item| item.id == "j").unwrap();
        assert_eq!(explicit.modules.performance_gc, "zgc");
    }

    #[test]
    fn migrates_performance_to_auto_once() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store {
            root: directory.path().to_path_buf(),
        };
        let raw = r##"[{"id":"i","name":"n","versionId":"1.21.11","loader":"fabric","color":"#ffffff","memoryMin":512,"memoryMax":4096,"resolutionWidth":1280,"resolutionHeight":720,"fullscreen":false,"closeOnLaunch":false,"createdAt":"2026-01-01T00:00:00Z","modules":{"performance":false,"performanceAuto":false,"performanceJvm":false}}]"##;
        std::fs::write(directory.path().join("instances.json"), raw).unwrap();
        store.migrate_performance_auto();
        let instances = store.instances().unwrap();
        let migrated = instances.iter().find(|item| item.id == "i").unwrap();
        assert!(migrated.modules.performance);
        assert!(migrated.modules.performance_auto);

        // L'utilisateur coupe ensuite le module : la migration ne doit pas se rejouer.
        let mut instances = instances;
        instances[0].modules.performance = false;
        store.save_instances(&instances).unwrap();
        store.migrate_performance_auto();
        let again = store.instances().unwrap();
        assert!(!again[0].modules.performance);
    }
}
