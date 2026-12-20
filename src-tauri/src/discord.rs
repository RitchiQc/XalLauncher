use crate::models::AppSettings;
use crate::store::Store;
use serde::Serialize;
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

/// Cadence maximale acceptée par Discord (≈5 mises à jour par 20 secondes) : 4,1 s
/// laisse une marge pour les mises à jour ponctuelles (changement de serveur).
const HEARTBEAT: Duration = Duration::from_millis(4_100);
/// Rafraîchissement de l'activité « prêt à jouer » hors partie (option dédiée).
const IDLE_REFRESH: Duration = Duration::from_secs(60);
/// Pause imposée après une erreur 4002 (limite de débit du serveur RPC).
const RATE_LIMIT_PAUSE: Duration = Duration::from_secs(20);
/// Discord limite les connexions IPC à deux par minute : reconnexion progressive.
const RECONNECT_START: Duration = Duration::from_secs(2);
const RECONNECT_MAX: Duration = Duration::from_secs(30);
const TICK: Duration = Duration::from_secs(1);
/// Code d'erreur RPC renvoyé quand le serveur limite les mises à jour d'activité.
const RATELIMITED: u32 = 4002;
/// Charge utile refusée : c'est le seul cas où le pid du jeu peut être en cause.
const INVALID_PAYLOAD: u32 = 4000;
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

/// Activité discrète affichée hors partie quand l'utilisateur choisit d'occuper le
/// statut : elle réserve le créneau Discord au launcher entre deux sessions de jeu.
pub fn idle_activity(language: &str) -> Value {
    let state = if language == "en" {
        "Ready to play"
    } else {
        "Prêt à jouer"
    };
    json!({
        "type": 0,
        "details": "XalLauncher",
        "state": state,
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

/// Commande `DEEP_LINK` (portée `rpc.local` : aucune authentification) utilisée pour
/// ouvrir directement la page « Jeux enregistrés » de Discord, seul endroit où le joueur
/// peut retirer l'activité d'une application concurrente comme Medal.
pub fn deep_link_payload(section: &str) -> Value {
    json!({
        "cmd": "DEEP_LINK",
        "nonce": uuid::Uuid::new_v4().to_string(),
        "args": { "type": "USER_SETTINGS", "params": { "section": section } },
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

#[derive(Clone, Debug)]
struct PresenceError {
    code: u32,
    message: String,
}

struct Presence {
    pipe: File,
    alive: Arc<AtomicBool>,
    error: Arc<Mutex<Option<PresenceError>>>,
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
                    let error = Arc::new(Mutex::new(None));
                    if let Ok(mut reader) = pipe.try_clone() {
                        let alive = Arc::clone(&alive);
                        let error = Arc::clone(&error);
                        std::thread::spawn(move || loop {
                            match read_frame(&mut reader) {
                                Ok(payload) => {
                                    if payload["evt"] != "ERROR" {
                                        continue;
                                    }
                                    let code = payload["data"]["code"].as_u64().unwrap_or(0) as u32;
                                    let message = payload["data"]["message"]
                                        .as_str()
                                        .unwrap_or("erreur sans message")
                                        .to_string();
                                    tracing::warn!(
                                        "Rich Presence : Discord a répondu {code} ({message})"
                                    );
                                    if let Ok(mut slot) = error.lock() {
                                        *slot = Some(PresenceError { code, message });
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
                        error,
                    });
                }
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    fn command(&mut self, payload: Value) -> io::Result<()> {
        if !self.alive.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "Connexion Discord perdue",
            ));
        }
        write_frame(&mut self.pipe, 1, &payload)
    }

    fn send(&mut self, activity: Value, pid: u32) -> io::Result<()> {
        self.command(set_activity_payload(activity, pid))
    }

    fn clear(&mut self, pid: u32) -> io::Result<()> {
        self.send(Value::Null, pid)
    }

    fn take_error(&self) -> Option<PresenceError> {
        self.error.lock().ok().and_then(|mut slot| slot.take())
    }
}

#[derive(Default)]
struct Inner {
    presence: Option<Presence>,
    games: Vec<Game>,
    /// Prochaine tentative de connexion et délai courant (backoff).
    retry_at: Option<Instant>,
    retry_delay: Duration,
    /// Pause imposée par la limite de débit de Discord : aucune trame avant.
    pause_until: Option<Instant>,
    last_sent: Option<Instant>,
    /// Signature de la dernière activité envoyée : rien n'est renvoyé sans changement.
    last_key: Option<String>,
    last_pid: u32,
    last_error: Option<String>,
    worker: bool,
    /// Discord a refusé le pid du jeu : on retombe sur le pid du launcher (par partie).
    own_pid: bool,
}

struct Game {
    id: String,
    pid: u32,
    started_at: i64,
    server: Option<String>,
    /// Le jeu a été lancé avec la détection Discord (javaw.exe + propriété inerte).
    detected: bool,
}

/// Rich Presence entretenu pendant toute la vie du launcher : la session IPC est ouverte
/// dès le démarrage (Discord ne retient qu'une application RPC, la première connectée),
/// un battement renvoie l'activité toutes les 4,1 secondes et la connexion est rétablie
/// automatiquement après un redémarrage de Discord. Une seule partie est affichée : la
/// dernière lancée.
pub struct Discord {
    store: Store,
    inner: Mutex<Inner>,
}

/// État exposé aux paramètres pour expliquer ce que fait réellement le Rich Presence.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub available: bool,
    pub enabled: bool,
    pub connected: bool,
    pub playing: bool,
    /// La partie en cours est lancée avec la détection Discord de Minecraft.
    pub game_detected: bool,
    pub pid_mode: String,
    pub last_error: Option<String>,
}

/// Décision prise sous verrou puis exécutée hors verrou : les écritures IPC vers Discord
/// ne doivent jamais bloquer le launcher ni la lecture des logs du jeu.
enum Step {
    None,
    Release {
        presence: Presence,
        last_pid: u32,
    },
    Update {
        presence: Option<Presence>,
        activity: Option<Value>,
        pid: u32,
        last_pid: u32,
        key: String,
        client: String,
    },
}

/// Reconnexion progressive (2, 4, 8, 16 puis 30 s) : Discord n'accepte que deux
/// connexions IPC par minute, inutile de marteler le pipe.
fn next_delay(current: Duration) -> Duration {
    if current < RECONNECT_START {
        RECONNECT_START
    } else {
        (current * 2).min(RECONNECT_MAX)
    }
}

/// Efface la carte du pid du jeu (processus mort) puis celle du launcher.
fn clear_card(presence: &mut Presence, last_pid: u32) -> io::Result<()> {
    let pid = if last_pid == 0 {
        std::process::id()
    } else {
        last_pid
    };
    let result = presence.clear(pid);
    if pid != std::process::id() {
        let _ = presence.clear(std::process::id());
    }
    result
}

/// Variante silencieuse utilisée quand la session est libérée : l'erreur n'a plus
/// d'intérêt, le pipe est de toute façon abandonné.
fn clear_activity(presence: &mut Presence, last_pid: u32) {
    let _ = clear_card(presence, last_pid);
}

/// Interprète une erreur Discord : la limite de débit met la présence en pause, une
/// activité refusée fait retomber sur le pid du launcher une seule fois par partie.
fn handle_error(inner: &mut Inner, error: &PresenceError, now: Instant) -> bool {
    inner.last_error = Some(format!("{} ({})", error.message, error.code));
    if error.code == RATELIMITED {
        inner.pause_until = Some(now + RATE_LIMIT_PAUSE);
        tracing::warn!("Rich Presence : limite de débit Discord (4002), pause de 20 s");
        return true;
    }
    if !inner.own_pid && error.code == INVALID_PAYLOAD && !inner.games.is_empty() {
        inner.own_pid = true;
        inner.last_key = None;
        tracing::warn!(
            "Rich Presence : activité refusée (code {}), pid du launcher utilisé pour cette partie",
            error.code
        );
        return true;
    }
    false
}

/// Activité à afficher (`None` : session maintenue sans carte), pid associé, signature
/// permettant d'éviter les renvois inutiles et délai de rafraîchissement.
fn plan(inner: &mut Inner, settings: &AppSettings, client: &str, now: Instant) -> Step {
    let wanted = if let Some(game) = inner.games.last() {
        let pid = if inner.own_pid || game.pid == 0 {
            std::process::id()
        } else {
            game.pid
        };
        let activity = activity(game.started_at, game.server.as_deref(), &settings.language);
        let key = format!(
            "game:{}:{}:{}:{}",
            game.id,
            game.started_at,
            game.server.as_deref().unwrap_or(""),
            pid
        );
        Some((Some(activity), pid, key, Some(HEARTBEAT)))
    } else if settings.discord_idle_presence {
        let key = format!("idle:{}", settings.language);
        Some((
            Some(idle_activity(&settings.language)),
            std::process::id(),
            key,
            Some(IDLE_REFRESH),
        ))
    } else if settings.discord_hold_session {
        // Session conservée sans rien afficher : elle garde le créneau IPC.
        Some((None, std::process::id(), "hold".to_string(), None))
    } else {
        None
    };

    let Some((activity, pid, key, keepalive)) = wanted else {
        // Ni partie ni maintien : on libère la session pour laisser la place.
        inner.last_key = None;
        inner.last_sent = None;
        return match inner.presence.take() {
            Some(presence) => Step::Release {
                presence,
                last_pid: inner.last_pid,
            },
            None => Step::None,
        };
    };

    if let Some(pause) = inner.pause_until {
        if now < pause {
            return Step::None;
        }
        inner.pause_until = None;
    }
    let min_gap = inner
        .last_sent
        .map_or(true, |last| now.duration_since(last) >= HEARTBEAT);
    let changed = inner.last_key.as_deref() != Some(key.as_str());
    let keepalive_due = keepalive.is_some_and(|delay| {
        inner
            .last_sent
            .map_or(true, |last| now.duration_since(last) >= delay)
    });
    if !min_gap || !(changed || keepalive_due) {
        return Step::None;
    }
    if inner.presence.is_none() && inner.retry_at.is_some_and(|retry| now < retry) {
        return Step::None;
    }
    Step::Update {
        presence: inner.presence.take(),
        activity,
        pid,
        last_pid: inner.last_pid,
        key,
        client: client.to_string(),
    }
}

impl Discord {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            inner: Mutex::new(Inner::default()),
        }
    }

    /// Ouvre la session IPC dès le démarrage du launcher. Discord n'affiche qu'une
    /// activité à la fois et retient la première application connectée : se connecter
    /// seulement au lancement d'un jeu laisse la place à Medal, CurseForge, etc.
    pub fn bootstrap(self: &Arc<Self>) {
        if !available() {
            return;
        }
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        if inner.worker {
            return;
        }
        inner.worker = true;
        drop(inner);
        let discord = Arc::clone(self);
        std::thread::spawn(move || discord.run());
    }

    pub fn attach(
        self: &Arc<Self>,
        id: &str,
        pid: u32,
        started_at: chrono::DateTime<chrono::Utc>,
        server: Option<String>,
        detected: bool,
    ) {
        if !available() {
            return;
        }
        self.bootstrap();
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        inner.games.retain(|game| game.id != id);
        inner.games.push(Game {
            id: id.to_string(),
            pid,
            started_at: started_at.timestamp_millis(),
            server: server.as_deref().and_then(display_server),
            detected,
        });
        // Nouvelle partie : le pid du jeu est retenté même après un refus précédent.
        inner.own_pid = false;
        inner.last_key = None;
    }

    pub fn set_server(&self, id: &str, server: Option<String>) {
        for _ in 0..20 {
            match self.inner.try_lock() {
                Ok(mut inner) => {
                    let mut changed = false;
                    if let Some(game) = inner.games.iter_mut().find(|game| game.id == id) {
                        let next = server.as_deref().and_then(display_server);
                        if game.server != next {
                            game.server = next;
                            changed = true;
                        }
                    }
                    if changed {
                        inner.last_key = None;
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
        let before = inner.games.len();
        inner.games.retain(|game| game.id != id);
        if inner.games.len() != before {
            inner.last_key = None;
        }
    }

    /// Option désactivée : l'activité est effacée et la session libérée pour laisser la
    /// place à une autre application. Les parties connues restent mémorisées pour
    /// reprendre immédiatement si l'utilisateur réactive l'option.
    pub fn shutdown(&self) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        inner.last_key = None;
        inner.last_sent = None;
        inner.pause_until = None;
        inner.retry_at = None;
        inner.own_pid = false;
        if let Some(mut presence) = inner.presence.take() {
            let last_pid = inner.last_pid;
            drop(inner);
            std::thread::spawn(move || clear_activity(&mut presence, last_pid));
        }
    }

    pub fn status(&self) -> Status {
        let settings = self.store.settings().unwrap_or_default();
        let Ok(inner) = self.inner.lock() else {
            return Status {
                available: available(),
                enabled: settings.discord_enabled,
                connected: false,
                playing: false,
                game_detected: false,
                pid_mode: "launcher".into(),
                last_error: None,
            };
        };
        Status {
            available: available(),
            enabled: settings.discord_enabled,
            connected: inner.presence.is_some(),
            playing: !inner.games.is_empty(),
            game_detected: inner.games.last().is_some_and(|game| game.detected),
            pid_mode: if inner.own_pid { "launcher" } else { "game" }.into(),
            last_error: inner.last_error.clone(),
        }
    }

    /// Ouvre la page « Jeux enregistrés » de Discord depuis la session IPC déjà ouverte
    /// (commande `DEEP_LINK`, portée `rpc.local`). `false` si Discord est absent.
    pub fn open_registered_games(&self) -> bool {
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        let Some(presence) = inner.presence.as_mut() else {
            return false;
        };
        presence.command(deep_link_payload("games")).is_ok()
    }

    fn run(self: Arc<Self>) {
        loop {
            self.tick();
            std::thread::sleep(TICK);
        }
    }

    fn tick(&self) {
        let settings = self.store.settings().unwrap_or_default();
        let now = Instant::now();
        let Some(client) = client_id() else {
            return;
        };
        let step = {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            // Discord a redémarré (pipe fermée) : on repart sur une connexion neuve.
            if inner
                .presence
                .as_ref()
                .is_some_and(|presence| !presence.alive.load(Ordering::Relaxed))
            {
                inner.presence = None;
                inner.retry_at = None;
                inner.pause_until = None;
                inner.last_key = None;
            }
            // Erreurs renvoyées par Discord depuis le dernier passage.
            if let Some(error) = inner
                .presence
                .as_ref()
                .and_then(|presence| presence.take_error())
            {
                handle_error(&mut inner, &error, now);
            }
            if !settings.discord_enabled {
                // Option désactivée : on efface et on libère la session.
                inner.last_key = None;
                inner.last_sent = None;
                inner.pause_until = None;
                inner.retry_at = None;
                inner.own_pid = false;
                match inner.presence.take() {
                    Some(presence) => Step::Release {
                        presence,
                        last_pid: inner.last_pid,
                    },
                    None => Step::None,
                }
            } else {
                plan(&mut inner, &settings, client, now)
            }
        };
        match step {
            Step::None => {}
            Step::Release {
                mut presence,
                last_pid,
            } => clear_activity(&mut presence, last_pid),
            Step::Update {
                mut presence,
                activity,
                pid,
                last_pid,
                key,
                client,
            } => {
                if presence.is_none() {
                    match Presence::connect(&client) {
                        Ok(connection) => presence = Some(connection),
                        Err(error) => {
                            tracing::debug!("Discord Rich Presence indisponible : {error}");
                            if let Ok(mut inner) = self.inner.lock() {
                                inner.retry_delay = next_delay(inner.retry_delay);
                                inner.retry_at = Some(Instant::now() + inner.retry_delay);
                            }
                            return;
                        }
                    }
                }
                let result = match (presence.as_mut(), activity) {
                    (Some(connection), Some(value)) => connection.send(value, pid),
                    (Some(connection), None) => clear_card(connection, last_pid),
                    (None, _) => Ok(()),
                };
                if let Ok(mut inner) = self.inner.lock() {
                    match result {
                        Ok(()) => {
                            inner.last_sent = Some(Instant::now());
                            inner.last_key = Some(key);
                            inner.last_pid = pid;
                            inner.retry_delay = Duration::ZERO;
                            inner.retry_at = None;
                        }
                        Err(error) => {
                            tracing::debug!("Rich Presence : envoi impossible ({error})");
                            inner.last_key = None;
                            inner.retry_delay = next_delay(inner.retry_delay);
                            inner.retry_at = Some(Instant::now() + inner.retry_delay);
                        }
                    }
                    inner.presence = presence;
                }
            }
        }
    }
}

#[tauri::command]
pub fn discord_available() -> bool {
    available()
}

/// État courant du Rich Presence, pour le diagnostic affiché dans les paramètres.
#[tauri::command]
pub fn discord_status(state: tauri::State<'_, crate::AppState>) -> Status {
    state.discord.status()
}

/// Ouvre la page « Jeux enregistrés » de Discord ; `false` si Discord n'est pas joignable
/// (l'interface retombe alors sur les instructions écrites).
#[tauri::command]
pub fn discord_open_registered_games(state: tauri::State<'_, crate::AppState>) -> bool {
    state.discord.open_registered_games()
}

#[cfg(test)]
mod tests {
    use super::{
        activity, deep_link_payload, display_server, handle_error, idle_activity, next_delay, plan,
        server_event, set_activity_payload, Game, Inner, PresenceError, ServerEvent, Step,
        HEARTBEAT, RATE_LIMIT_PAUSE,
    };
    use crate::models::AppSettings;
    use std::time::{Duration, Instant};

    fn game(pid: u32) -> Game {
        Game {
            id: "test".into(),
            pid,
            started_at: 0,
            server: None,
            detected: false,
        }
    }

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

    #[test]
    fn idle_presence_is_translated_and_discreet() {
        let french = idle_activity("fr");
        assert_eq!(french["details"], "XalLauncher");
        assert_eq!(french["state"], "Prêt à jouer");
        assert_eq!(french["type"], 0);
        assert!(french["timestamps"].is_null());
        assert_eq!(idle_activity("en")["state"], "Ready to play");
    }

    #[test]
    fn deep_link_opens_the_registered_games_page() {
        let payload = deep_link_payload("games");
        assert_eq!(payload["cmd"], "DEEP_LINK");
        assert_eq!(payload["args"]["type"], "USER_SETTINGS");
        assert_eq!(payload["args"]["params"]["section"], "games");
        assert!(payload["nonce"]
            .as_str()
            .is_some_and(|value| !value.is_empty()));
    }

    #[test]
    fn heartbeat_stays_under_the_discord_limit() {
        // Discord accepte environ cinq mises à jour d'activité par vingt secondes.
        assert!(HEARTBEAT >= Duration::from_millis(4_000));
        assert!(HEARTBEAT * 5 >= Duration::from_secs(20));
    }

    #[test]
    fn reconnect_backoff_is_bounded() {
        let mut delay = Duration::ZERO;
        let mut steps = Vec::new();
        for _ in 0..7 {
            delay = next_delay(delay);
            steps.push(delay.as_secs());
        }
        assert_eq!(steps, vec![2, 4, 8, 16, 30, 30, 30]);
    }

    #[test]
    fn rate_limit_pauses_without_detaching_the_game() {
        let mut inner = Inner::default();
        inner.games.push(game(4242));
        let now = Instant::now();
        assert!(handle_error(
            &mut inner,
            &PresenceError {
                code: 4002,
                message: "You are being rate limited".into(),
            },
            now
        ));
        assert!(!inner.own_pid, "un 4002 ne doit pas détacher la carte du jeu");
        assert_eq!(inner.pause_until, Some(now + RATE_LIMIT_PAUSE));
        assert!(inner
            .last_error
            .as_deref()
            .is_some_and(|value| value.contains("4002")));
    }

    #[test]
    fn refused_activity_falls_back_to_the_launcher_once() {
        let mut inner = Inner::default();
        inner.games.push(game(4242));
        let refused = PresenceError {
            code: 4000,
            message: "Invalid activity".into(),
        };
        assert!(handle_error(&mut inner, &refused, Instant::now()));
        assert!(inner.own_pid);
        assert!(inner.last_key.is_none());
        assert!(!handle_error(&mut inner, &refused, Instant::now()));
    }

    #[test]
    fn unrelated_errors_keep_the_game_pid() {
        let mut inner = Inner::default();
        inner.games.push(game(4242));
        assert!(!handle_error(
            &mut inner,
            &PresenceError {
                code: 4005,
                message: "Invalid channel".into(),
            },
            Instant::now()
        ));
        assert!(!inner.own_pid, "seule une charge utile invalide justifie le repli");
        assert!(inner.last_error.is_some());
    }

    #[test]
    fn plans_the_game_pid_unless_discord_refused_it() {
        let settings = AppSettings::default();
        let mut inner = Inner::default();
        inner.games.push(game(4242));
        match plan(&mut inner, &settings, "1234", Instant::now()) {
            Step::Update {
                pid,
                activity,
                key,
                ..
            } => {
                assert_eq!(pid, 4242);
                assert!(activity.is_some());
                assert!(key.starts_with("game:"));
            }
            _ => panic!("aucune mise à jour planifiée"),
        }
        inner.own_pid = true;
        inner.last_key = None;
        match plan(&mut inner, &settings, "1234", Instant::now()) {
            Step::Update { pid, .. } => assert_eq!(pid, std::process::id()),
            _ => panic!("aucune mise à jour planifiée"),
        }
    }

    #[test]
    fn does_not_resend_an_unchanged_activity_before_the_heartbeat() {
        let settings = AppSettings::default();
        let mut inner = Inner::default();
        inner.games.push(game(4242));
        let now = Instant::now();
        match plan(&mut inner, &settings, "1234", now) {
            Step::Update { key, .. } => {
                inner.last_key = Some(key);
                inner.last_sent = Some(now);
            }
            _ => panic!("première activité attendue"),
        }
        assert!(matches!(
            plan(&mut inner, &settings, "1234", now + Duration::from_secs(1)),
            Step::None
        ));
        assert!(matches!(
            plan(&mut inner, &settings, "1234", now + HEARTBEAT),
            Step::Update { .. }
        ));
    }

    #[test]
    fn holds_the_session_without_displaying_a_card() {
        let mut settings = AppSettings::default();
        settings.discord_hold_session = true;
        settings.discord_idle_presence = false;
        let mut inner = Inner::default();
        match plan(&mut inner, &settings, "1234", Instant::now()) {
            Step::Update {
                activity,
                key,
                pid,
                ..
            } => {
                assert!(activity.is_none());
                assert_eq!(key, "hold");
                assert_eq!(pid, std::process::id());
            }
            _ => panic!("session maintenue attendue"),
        }
        settings.discord_hold_session = false;
        let mut idle_inner = Inner::default();
        assert!(matches!(
            plan(&mut idle_inner, &settings, "1234", Instant::now()),
            Step::None
        ));
    }
}
