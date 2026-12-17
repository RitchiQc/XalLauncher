use crate::store::Store;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Identifiant d'application Discord fourni à la compilation (`XAL_DISCORD_CLIENT_ID`).
/// Comme le client ID Microsoft, cette valeur est publique et ne doit jamais être un secret.
pub fn client_id() -> Option<&'static str> {
    option_env!("XAL_DISCORD_CLIENT_ID").filter(|value| !value.trim().is_empty())
}

pub fn available() -> bool {
    client_id().is_some()
}

/// Cadence maximale acceptée par Discord (≈5 mises à jour par 20 secondes).
const HEARTBEAT: Duration = Duration::from_secs(4);
/// Discord limite les connexions IPC à deux par minute : pas de reconnexion en boucle.
const RECONNECT_DELAY: Duration = Duration::from_secs(30);
const TICK: Duration = Duration::from_secs(1);
/// Clé de l'image téléversée dans le portail développeur (Rich Presence > Art Assets).
const LARGE_IMAGE: &str = "logo";
const MAX_SERVER_CHARS: usize = 100;

/// Charge utile RPC : aucune donnée sensible, textes fixes et serveur optionnel.
pub fn activity(started_ms: i64, server: Option<&str>, language: &str) -> Value {
    let label = if language == "en" {
        "In game"
    } else {
        "En jeu"
    };
    let state = match server {
        Some(server) => format!("{label} · {server}"),
        None => label.to_string(),
    };
    json!({
        "type": 0,
        "details": "XalLauncher",
        "state": state,
        "timestamps": { "start": started_ms },
        "assets": { "large_image": LARGE_IMAGE, "large_text": "XalLauncher" },
        "instance": false,
    })
}

/// Charge utile `SET_ACTIVITY`. Le pid est celui du processus du jeu : Discord y
/// rattache l'activité, ce qui la place au même niveau que celle d'une application
/// qui suit le jeu (Medal, par exemple).
pub fn set_activity_payload(activity: Value, pid: u32) -> Value {
    json!({
        "cmd": "SET_ACTIVITY",
        "nonce": uuid::Uuid::new_v4().to_string(),
        "args": { "pid": pid, "activity": activity },
    })
}

/// Normalise une adresse de serveur pour l'affichage : hôte seul, borné en longueur.
pub fn display_server(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let host = match raw.rsplit_once(':') {
        Some((host, port))
            if !port.is_empty() && port.chars().all(|value| value.is_ascii_digit()) =>
        {
            host
        }
        _ => raw,
    };
    let host = host
        .trim_matches(|value| value == '\'' || value == '"')
        .trim();
    if host.is_empty()
        || host.len() > 255
        || host
            .chars()
            .any(|value| value.is_control() || value.is_whitespace())
    {
        return None;
    }
    Some(host.chars().take(MAX_SERVER_CHARS).collect())
}

pub enum ServerEvent {
    Join(String),
    Leave,
}

/// Détecte une connexion ou une déconnexion serveur dans une ligne du log Minecraft.
pub fn server_event(line: &str) -> Option<ServerEvent> {
    // Le mod voicechat journalise « Connecting to voice chat server: '…' » : sans virgule, il est ignoré.
    if !line.contains("voice chat") {
        if let Some(index) = line.rfind("Connecting to ") {
            if let Some((host, port)) = line[index + "Connecting to ".len()..]
                .trim()
                .rsplit_once(", ")
            {
                if !port.is_empty() && port.chars().all(|value| value.is_ascii_digit()) {
                    if let Some(host) = display_server(host) {
                        return Some(ServerEvent::Join(host));
                    }
                }
            }
        }
    }
    if line.contains("Client disconnected with reason:")
        || line.contains("Disconnected from server")
        || line.contains("Connection lost")
    {
        return Some(ServerEvent::Leave);
    }
    None
}

fn write_frame(pipe: &mut impl Write, op: u32, payload: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(payload)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    pipe.write_all(&op.to_le_bytes())?;
    pipe.write_all(&(body.len() as u32).to_le_bytes())?;
    pipe.write_all(&body)?;
    pipe.flush()
}

fn read_frame(pipe: &mut impl Read) -> io::Result<Value> {
    let mut header = [0u8; 8];
    pipe.read_exact(&mut header)?;
    let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if length > 64 * 1024 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Trame Discord trop longue",
        ));
    }
    let mut body = vec![0u8; length];
    pipe.read_exact(&mut body)?;
    Ok(serde_json::from_slice(&body).unwrap_or(Value::Null))
}

struct Presence {
    pipe: File,
    alive: Arc<AtomicBool>,
    rejected: Arc<AtomicBool>,
    pid: u32,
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
                    let alive = Arc::new(AtomicBool::new(true));
                    let rejected = Arc::new(AtomicBool::new(false));
                    if let Ok(mut reader) = pipe.try_clone() {
                        let alive = Arc::clone(&alive);
                        let rejected = Arc::clone(&rejected);
                        std::thread::spawn(move || loop {
                            match read_frame(&mut reader) {
                                Ok(payload) => {
                                    if payload["evt"] == "ERROR" {
                                        rejected.store(true, Ordering::Relaxed);
                                        tracing::warn!(
                                            "Discord a refusé l’activité Rich Presence : {}",
                                            payload["data"]["message"]
                                        );
                                    }
                                }
                                Err(_) => {
                                    alive.store(false, Ordering::Relaxed);
                                    return;
                                }
                            }
                        });
                    }
                    return Ok(Self {
                        pipe,
                        alive,
                        rejected,
                        pid: std::process::id(),
                    });
                }
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    fn send(&mut self, activity: Value, pid: u32) -> io::Result<()> {
        if !self.alive.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "Connexion Discord perdue",
            ));
        }
        self.pid = pid;
        write_frame(&mut self.pipe, 1, &set_activity_payload(activity, pid))
    }

    fn clear(&mut self) -> io::Result<()> {
        let pid = self.pid;
        self.send(Value::Null, pid)
    }
}

#[derive(Default)]
struct Inner {
    presence: Option<Presence>,
    games: Vec<Game>,
    retry_at: Option<Instant>,
    last_sent: Option<Instant>,
    worker: bool,
    /// Discord a refusé le pid du jeu : on retombe sur le pid du launcher.
    own_pid: bool,
}

struct Game {
    id: String,
    pid: u32,
    started_at: i64,
    server: Option<String>,
}

/// Rich Presence entretenu tant qu'une partie tourne : un battement renvoie l'activité
/// toutes les 4 secondes (maximum toléré par Discord, qui ne conserve que la dernière
/// écrite et perd la présence quand son client redémarre) et la connexion IPC est
/// rétablie automatiquement. Une seule activité est affichée : la dernière partie lancée.
pub struct Discord {
    store: Store,
    inner: Mutex<Inner>,
}

/// Décision prise sous verrou puis exécutée hors verrou : les écritures IPC vers Discord
/// ne doivent jamais bloquer le launcher ni la lecture des logs du jeu.
enum Step {
    Stop,
    Idle,
    Clear(Presence),
    ClearAndKeep(Presence),
    Update {
        presence: Option<Presence>,
        activity: Value,
        pid: u32,
        client: String,
        retry: Option<Instant>,
    },
}

/// La connexion IPC est conservée entre deux parties (Discord limite les pipes à deux
/// ouvertures par minute) ; elle est simplement réutilisée au lancement suivant.
fn keep_connection(inner: &Mutex<Inner>, presence: Presence) {
    if let Ok(mut inner) = inner.lock() {
        inner.presence = Some(presence);
    }
}

impl Discord {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            inner: Mutex::new(Inner::default()),
        }
    }

    pub fn attach(
        self: &Arc<Self>,
        id: &str,
        pid: u32,
        started_at: chrono::DateTime<chrono::Utc>,
        server: Option<String>,
    ) {
        if !available() {
            return;
        }
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        inner.games.retain(|game| game.id != id);
        inner.games.push(Game {
            id: id.to_string(),
            pid,
            started_at: started_at.timestamp_millis(),
            server: server.as_deref().and_then(display_server),
        });
        inner.last_sent = None;
        let spawn = !inner.worker;
        inner.worker = true;
        drop(inner);
        if spawn {
            let discord = Arc::clone(self);
            std::thread::spawn(move || discord.run());
        }
    }

    pub fn set_server(&self, id: &str, server: Option<String>) {
        for _ in 0..20 {
            match self.inner.try_lock() {
                Ok(mut inner) => {
                    if let Some(game) = inner.games.iter_mut().find(|game| game.id == id) {
                        game.server = server.as_deref().and_then(display_server);
                    }
                    return;
                }
                Err(std::sync::TryLockError::WouldBlock) => {
                    std::thread::sleep(Duration::from_millis(2))
                }
                Err(std::sync::TryLockError::Poisoned(_)) => return,
            }
        }
    }

    /// Retire la partie : l'effacement de la présence est fait par le worker, hors verrou.
    pub fn detach(&self, id: &str) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        inner.games.retain(|game| game.id != id);
        if inner.games.is_empty() {
            inner.last_sent = None;
        }
    }

    /// Efface la présence sans oublier les parties en cours, pour reprendre
    /// immédiatement si l'utilisateur réactive l'option.
    pub fn shutdown(&self) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        if let Some(mut presence) = inner.presence.take() {
            inner.retry_at = None;
            drop(inner);
            std::thread::spawn(move || {
                let _ = presence.clear();
            });
        }
    }

    fn run(self: Arc<Self>) {
        while self.tick() {
            std::thread::sleep(TICK);
        }
    }

    fn tick(&self) -> bool {
        let now = Instant::now();
        let settings = self.store.settings().unwrap_or_default();
        let step = {
            let Ok(mut inner) = self.inner.lock() else {
                return false;
            };
            // Discord a redémarré (pipe fermée) : on repart sur une connexion neuve.
            if inner
                .presence
                .as_ref()
                .is_some_and(|presence| !presence.alive.load(Ordering::Relaxed))
            {
                inner.presence = None;
                inner.retry_at = None;
            }
            let client = client_id();
            if inner.games.is_empty() || client.is_none() {
                inner.worker = false;
                inner.last_sent = None;
                match inner.presence.take() {
                    Some(presence) => Step::Clear(presence),
                    None => Step::Stop,
                }
            } else if !settings.discord_enabled {
                // Option désactivée : on efface sans arrêter le worker (réactivation immédiate).
                match inner.presence.take() {
                    Some(presence) => Step::ClearAndKeep(presence),
                    None => Step::Idle,
                }
            } else if inner
                .last_sent
                .is_some_and(|last| now.duration_since(last) < HEARTBEAT)
            {
                Step::Idle
            } else {
                let rejected = inner
                    .presence
                    .as_ref()
                    .is_some_and(|presence| presence.rejected.load(Ordering::Relaxed));
                if rejected && !inner.own_pid {
                    inner.own_pid = true;
                    inner.last_sent = None;
                    tracing::warn!(
                        "Rich Presence : pid du jeu refusé par Discord, retour au pid du launcher"
                    );
                    return true;
                }
                let (started_at, server, game_pid) = inner
                    .games
                    .last()
                    .map(|game| (game.started_at, game.server.clone(), game.pid))
                    .unwrap_or((0, None, 0));
                let pid = if inner.own_pid || game_pid == 0 {
                    std::process::id()
                } else {
                    game_pid
                };
                let activity = activity(started_at, server.as_deref(), &settings.language);
                inner.last_sent = Some(now);
                Step::Update {
                    presence: inner.presence.take(),
                    activity,
                    pid,
                    client: client.unwrap_or_default().to_string(),
                    retry: inner.retry_at,
                }
            }
        };
        match step {
            Step::Stop => false,
            Step::Idle => true,
            Step::Clear(mut presence) => {
                let _ = presence.clear();
                keep_connection(&self.inner, presence);
                false
            }
            Step::ClearAndKeep(mut presence) => {
                let _ = presence.clear();
                keep_connection(&self.inner, presence);
                true
            }
            Step::Update {
                mut presence,
                activity,
                pid,
                client,
                retry,
            } => {
                if presence.is_none() {
                    if retry.is_some_and(|retry| now < retry) {
                        return true;
                    }
                    match Presence::connect(&client) {
                        Ok(connection) => presence = Some(connection),
                        Err(error) => {
                            tracing::debug!("Discord Rich Presence indisponible : {error}");
                            if let Ok(mut inner) = self.inner.lock() {
                                inner.retry_at = Some(now + RECONNECT_DELAY);
                            }
                            return true;
                        }
                    }
                }
                if let Some(connection) = presence.as_mut() {
                    if connection.send(activity, pid).is_err() {
                        if let Ok(mut inner) = self.inner.lock() {
                            inner.retry_at = Some(now + RECONNECT_DELAY);
                        }
                        return true;
                    }
                }
                if let Ok(mut inner) = self.inner.lock() {
                    inner.presence = presence;
                }
                true
            }
        }
    }
}

#[tauri::command]
pub fn discord_available() -> bool {
    available()
}

#[cfg(test)]
mod tests {
    use super::{activity, display_server, server_event, set_activity_payload, ServerEvent};

    #[test]
    fn shows_fixed_texts_and_the_launcher_artwork() {
        let french = activity(1_700_000_000_000, None, "fr");
        assert_eq!(french["details"], "XalLauncher");
        assert_eq!(french["state"], "En jeu");
        assert_eq!(french["type"], 0);
        assert_eq!(french["instance"], false);
        assert_eq!(french["assets"]["large_image"], "logo");
        assert_eq!(french["assets"]["large_text"], "XalLauncher");
        assert_eq!(french["timestamps"]["start"], 1_700_000_000_000_i64);
    }

    #[test]
    fn sends_the_game_process_id_in_set_activity() {
        let payload = set_activity_payload(activity(0, None, "fr"), 4242);
        assert_eq!(payload["cmd"], "SET_ACTIVITY");
        assert_eq!(payload["args"]["pid"], 4242);
        assert_eq!(payload["args"]["activity"]["details"], "XalLauncher");
        assert!(payload["nonce"]
            .as_str()
            .is_some_and(|value| !value.is_empty()));
    }

    #[test]
    fn displays_the_server_in_the_requested_language() {
        let french = activity(0, Some("play.example.fr"), "fr");
        assert_eq!(french["state"], "En jeu · play.example.fr");
        let english = activity(0, Some("play.example.fr"), "en");
        assert_eq!(english["state"], "In game · play.example.fr");
        assert_eq!(english["details"], "XalLauncher");
    }

    #[test]
    fn keeps_the_start_time_between_updates() {
        let first = activity(1_700_000_000_000, None, "fr");
        let second = activity(1_700_000_000_000, None, "fr");
        assert_eq!(first["timestamps"], second["timestamps"]);
        assert_eq!(first["state"], second["state"]);
    }

    #[test]
    fn normalizes_server_addresses() {
        assert_eq!(
            display_server("play.example.fr:25565").as_deref(),
            Some("play.example.fr")
        );
        assert_eq!(
            display_server(" 51.79.10.4 ").as_deref(),
            Some("51.79.10.4")
        );
        assert_eq!(display_server("[::1]:25565").as_deref(), Some("[::1]"));
        assert_eq!(display_server("").as_deref(), None);
        assert_eq!(display_server("play example.fr").as_deref(), None);
        assert_eq!(display_server(&"a".repeat(300)).as_deref(), None);
        assert_eq!(
            display_server(&"a".repeat(150)).map(|value| value.chars().count()),
            Some(100)
        );
    }

    #[test]
    fn detects_server_joins_in_the_game_log() {
        match server_event("[12:13:22] [Render thread/INFO]: Connecting to play.example.fr, 25565")
        {
            Some(ServerEvent::Join(host)) => assert_eq!(host, "play.example.fr"),
            _ => panic!("connexion non détectée"),
        }
    }

    #[test]
    fn ignores_voice_chat_and_unrelated_lines() {
        assert!(server_event(
            "[20:43:29] [Render thread/INFO]: [voicechat] Connecting to voice chat server: '127.0.0.1:44739'"
        )
        .is_none());
        assert!(
            server_event("[10:51:15] [Render thread/INFO]: Backend library: LWJGL 3.3.3").is_none()
        );
    }

    #[test]
    fn detects_disconnections() {
        assert!(matches!(
            server_event(
                "[12:13:23] [Render thread/WARN]: Client disconnected with reason: Network Protocol Error"
            ),
            Some(ServerEvent::Leave)
        ));
        assert!(matches!(
            server_event("[10:51:58] [Render thread/INFO]: Disconnected from server"),
            Some(ServerEvent::Leave)
        ));
        assert!(matches!(
            server_event("[10:51:58] [Render thread/WARN]: Connection lost, reconnecting"),
            Some(ServerEvent::Leave)
        ));
    }
}
