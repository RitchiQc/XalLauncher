use crate::models::{Instance, Loader};
use serde_json::{json, Value};
use std::fs::File;
use std::io::{self, Write};

/// Identifiant d'application Discord fourni à la compilation (`XAL_DISCORD_CLIENT_ID`).
/// Comme le client ID Microsoft, cette valeur est publique et ne doit jamais être un secret.
pub fn client_id() -> Option<&'static str> {
    option_env!("XAL_DISCORD_CLIENT_ID").filter(|value| !value.trim().is_empty())
}

pub fn available() -> bool {
    client_id().is_some()
}

fn loader_label(loader: Loader) -> &'static str {
    match loader {
        Loader::Vanilla => "Vanilla",
        Loader::Fabric => "Fabric",
        Loader::Quilt => "Quilt",
        Loader::Forge => "Forge",
        Loader::Neoforge => "NeoForge",
        Loader::Horizon => "Horizon",
    }
}

/// Charge utile RPC : aucune donnée sensible, le nom d'instance est masquable.
pub fn activity(instance: &Instance, started_ms: i64, show_instance: bool) -> Value {
    let loader = loader_label(instance.loader);
    let state = if instance.loader == Loader::Vanilla {
        instance.version_id.clone()
    } else {
        format!("{loader} · {}", instance.version_id)
    };
    let details = if show_instance {
        instance.name.clone()
    } else {
        "XalLauncher".to_string()
    };
    json!({
        "type": 0,
        "details": details,
        "state": state,
        "timestamps": { "start": started_ms },
        "instance": false,
    })
}

fn write_frame(pipe: &mut File, op: u32, payload: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(payload)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    pipe.write_all(&op.to_le_bytes())?;
    pipe.write_all(&(body.len() as u32).to_le_bytes())?;
    pipe.write_all(&body)?;
    pipe.flush()
}

pub struct Presence {
    pipe: File,
}

impl Presence {
    fn connect(client_id: &str) -> io::Result<Self> {
        let mut last = io::Error::new(io::ErrorKind::NotFound, "Client Discord introuvable");
        for index in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{index}");
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
            {
                Ok(mut pipe) => {
                    write_frame(&mut pipe, 0, &json!({ "v": 1, "client_id": client_id }))?;
                    return Ok(Self { pipe });
                }
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    fn send(&mut self, activity: Value) -> io::Result<()> {
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "nonce": uuid::Uuid::new_v4().to_string(),
            "args": { "pid": std::process::id(), "activity": activity },
        });
        write_frame(&mut self.pipe, 1, &payload)
    }

    pub(crate) fn clear(&mut self) -> io::Result<()> {
        self.send(Value::Null)
    }
}

/// Affiche la présence au lancement du jeu. Toute erreur est ignorée : Discord
/// fermé ou absent ne doit jamais empêcher de jouer.
pub fn start(
    state: &crate::AppState,
    instance: &Instance,
    started_at: chrono::DateTime<chrono::Utc>,
) {
    let Some(client_id) = client_id() else { return };
    let Ok(settings) = state.store.settings() else {
        return;
    };
    if !settings.discord_enabled {
        return;
    }
    let payload = activity(
        instance,
        started_at.timestamp_millis(),
        settings.discord_show_instance,
    );
    let Ok(mut slot) = state.discord.lock() else {
        return;
    };
    if let Some(presence) = slot.as_mut() {
        if presence.send(payload.clone()).is_ok() {
            return;
        }
    }
    *slot = None;
    match Presence::connect(client_id) {
        Ok(mut presence) => {
            if presence.send(payload).is_ok() {
                *slot = Some(presence);
            }
        }
        Err(error) => tracing::debug!("Discord Rich Presence indisponible : {error}"),
    }
}

pub fn stop(state: &crate::AppState) {
    let Ok(mut slot) = state.discord.lock() else {
        return;
    };
    if let Some(mut presence) = slot.take() {
        let _ = presence.clear();
    }
}

#[tauri::command]
pub fn discord_available() -> bool {
    available()
}

#[cfg(test)]
mod tests {
    use super::{activity, loader_label};
    use crate::models::{Instance, Loader, ModuleState};
    use chrono::Utc;
    use std::path::PathBuf;

    fn instance() -> Instance {
        Instance {
            id: "inst".into(),
            name: "Test pack".into(),
            version_id: "1.21.1".into(),
            loader: Loader::Fabric,
            loader_version: Some("0.16.9".into()),
            color: "#8b5cf6".into(),
            memory_min: 512,
            memory_max: 4096,
            resolution_width: 1280,
            resolution_height: 720,
            fullscreen: false,
            close_on_launch: false,
            java_path: None::<PathBuf>,
            java_major: None,
            jvm_arguments: String::new(),
            server_address: None,
            icon_url: None,
            icon_file: None,
            modules: ModuleState::default(),
            created_at: Utc::now(),
            last_played_at: None,
            total_play_seconds: 0,
        }
    }

    #[test]
    fn shows_instance_name_or_hides_it() {
        let shown = activity(&instance(), 1_700_000_000_000, true);
        assert_eq!(shown["details"], "Test pack");
        assert_eq!(shown["state"], "Fabric · 1.21.1");
        assert_eq!(shown["timestamps"]["start"], 1_700_000_000_000_i64);
        assert_eq!(shown["instance"], false);

        let hidden = activity(&instance(), 1_700_000_000_000, false);
        assert_eq!(hidden["details"], "XalLauncher");
    }

    #[test]
    fn vanilla_only_shows_the_version() {
        let vanilla = Instance {
            loader: Loader::Vanilla,
            ..instance()
        };
        assert_eq!(activity(&vanilla, 0, true)["state"], "1.21.1");
    }

    #[test]
    fn labels_every_loader() {
        assert_eq!(loader_label(Loader::Vanilla), "Vanilla");
        assert_eq!(loader_label(Loader::Fabric), "Fabric");
        assert_eq!(loader_label(Loader::Quilt), "Quilt");
        assert_eq!(loader_label(Loader::Forge), "Forge");
        assert_eq!(loader_label(Loader::Neoforge), "NeoForge");
        assert_eq!(loader_label(Loader::Horizon), "Horizon");
    }
}
