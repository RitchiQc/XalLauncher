use crate::error::{AppError, Result, ResultExt};
use crate::models::Instance;
use crate::store::Store;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

/// Cadence de surveillance du processus du jeu.
const POLL: Duration = Duration::from_secs(4);
/// Deux détections consécutives avant de conclure à un blocage (évite les faux positifs).
const CONFIRMATIONS: usize = 2;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        win::alive(pid)
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        false
    }
}

fn hung(pid: u32) -> bool {
    #[cfg(windows)]
    {
        win::hung(pid)
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        false
    }
}

fn tool_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Force la fermeture du processus et de ses enfants (taskkill /T) : dernier recours
/// quand le JVM ne répond plus ou que `Child::kill` n’a plus de handle valide.
pub fn taskkill(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let mut command = tool_command(if cfg!(windows) { "taskkill" } else { "kill" });
    if cfg!(windows) {
        command.args(["/F", "/T", "/PID", &pid.to_string()]);
    } else {
        command.args(["-9", &pid.to_string()]);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// Fin d’un fichier texte, bornée en lignes et en caractères (les logs moddés dépassent
/// facilement plusieurs mégaoctets).
pub(crate) fn tail_lines(path: &Path, max_lines: usize, max_chars: usize) -> String {
    let Ok(mut file) = fs::File::open(path) else {
        return String::new();
    };
    let mut text = String::new();
    if file.read_to_string(&mut text).is_err() {
        return String::new();
    }
    let mut end = text.len();
    let mut start = 0;
    let mut lines = 0;
    while end > 0 {
        match text[..end].rfind('\n') {
            Some(index) => {
                lines += 1;
                start = index + 1;
                end = index;
                if lines > max_lines {
                    break;
                }
            }
            None => {
                start = 0;
                break;
            }
        }
    }
    let content = &text[start..];
    let characters: Vec<char> = content.chars().collect();
    if characters.len() > max_chars {
        return characters[characters.len() - max_chars..].iter().collect();
    }
    content.to_string()
}

fn java_of(store: &Store, instance: &Instance) -> Option<PathBuf> {
    if let Some(path) = &instance.java_path {
        if path.is_file() {
            return Some(path.clone());
        }
    }
    let major = instance.java_major?;
    for name in [format!("jdk-{major}"), major.to_string()] {
        let path = store
            .root()
            .join("runtimes")
            .join(name)
            .join("bin")
            .join(if cfg!(windows) { "java.exe" } else { "java" });
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn find_tool(directory: &Path, depth: usize, names: &[&str]) -> Option<PathBuf> {
    let entries = fs::read_dir(directory).ok()?;
    let mut directories = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if names.iter().any(|wanted| name == *wanted) {
                return Some(path);
            }
        } else if path.is_dir() {
            directories.push(path);
        }
    }
    if depth == 0 {
        return None;
    }
    directories
        .iter()
        .find_map(|path| find_tool(path, depth - 1, names))
}

/// Localise `jstack` : à côté du Java de l’instance, sinon dans un JDK géré par le
/// launcher (les JRE n’embarquent pas l’outil).
fn dump_tool(store: &Store, java: Option<&Path>) -> Option<PathBuf> {
    let names: &[&str] = &[if cfg!(windows) { "jstack.exe" } else { "jstack" }];
    if let Some(directory) = java.and_then(Path::parent) {
        if let Some(path) = find_tool(directory, 0, names) {
            return Some(path);
        }
    }
    find_tool(&store.root().join("runtimes"), 3, names)
}

fn run_tool(tool: &Path, arguments: &[String]) -> Result<String> {
    let output = tool_command(tool)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .context("Exécution de l’outil de diagnostic")?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok(text)
}

/// Écrit un rapport de blocage : dump des threads Java, puis fin des logs du jeu et du
/// launcher. Sans dump des threads, un jeu figé ne laisse aucune trace exploitable.
pub fn capture(store: &Store, id: &str, pid: u32, java: Option<&Path>) -> Result<PathBuf> {
    if pid == 0 {
        return Err(AppError::new("Processus du jeu introuvable"));
    }
    let directory = store.root().join("logs");
    fs::create_dir_all(&directory)?;
    let local = chrono::Local::now();
    let path = directory.join(format!("{id}-hang-{}.txt", local.format("%Y%m%d-%H%M%S")));
    let instance = store.instance(id).ok();
    let java = java
        .map(Path::to_path_buf)
        .or_else(|| instance.as_ref().and_then(|instance| java_of(store, instance)));
    let mut report = format!(
        "XalLauncher — diagnostic de blocage\nInstance : {id}\nPID : {pid}\nDate : {}\n\n",
        local.format("%d/%m/%Y %H:%M:%S")
    );
    match dump_tool(store, java.as_deref()) {
        Some(tool) => {
            let name = tool
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            report.push_str(&format!("== {name} -l {pid} ==\n"));
            match run_tool(&tool, &["-l".into(), pid.to_string()]) {
                Ok(output) => report.push_str(&output),
                Err(error) => report.push_str(&format!("Échec : {error}\n")),
            }
            report.push_str("\n\n");
        }
        None => report.push_str("Aucun outil de dump Java (jstack) disponible.\n\n"),
    }
    for (title, file) in [
        (
            "Logs du jeu (latest.log)",
            store.game_dir(id).join("logs").join("latest.log"),
        ),
        (
            "Logs du launcher",
            store.root().join("logs").join(format!("{id}.log")),
        ),
    ] {
        let tail = tail_lines(&file, 200, 40_000);
        if !tail.trim().is_empty() {
            report.push_str(&format!("== {title} (fin) ==\n{tail}\n\n"));
        }
    }
    fs::write(&path, report)?;
    Ok(path)
}

/// Surveille le processus du jeu : si sa fenêtre cesse de répondre, capture un rapport et
/// prévient l’interface. Le thread s’arrête de lui-même à la fin du processus.
pub fn start(app: AppHandle, store: Store, id: String, pid: u32, java: Option<PathBuf>) {
    if pid == 0 {
        return;
    }
    std::thread::spawn(move || {
        let mut strikes = 0usize;
        let mut reported = false;
        while alive(pid) {
            std::thread::sleep(POLL);
            if !alive(pid) {
                return;
            }
            if !hung(pid) {
                strikes = 0;
                reported = false;
                continue;
            }
            strikes += 1;
            if strikes < CONFIRMATIONS || reported {
                continue;
            }
            reported = true;
            let dump = capture(&store, &id, pid, java.as_deref())
                .map(|path| path.to_string_lossy().to_string())
                .unwrap_or_default();
            tracing::warn!("Le jeu ne répond plus (pid {pid}) : {dump}");
            let _ = app.emit(
                "game-hang",
                serde_json::json!({ "instanceId": id, "pid": pid, "dump": dump }),
            );
        }
    });
}

pub(crate) fn running_pid(store: &Store, id: &str) -> Option<u32> {
    store
        .running()
        .ok()?
        .into_iter()
        .find(|entry| entry.id == id && alive(entry.pid))
        .map(|entry| entry.pid)
}

/// Identifiants des jeux réellement en cours d’exécution, y compris ceux lancés par une
/// session précédente du launcher. Les entrées mortes sont purgées.
pub(crate) fn live_running(store: &Store) -> Vec<String> {
    let entries = store.running().unwrap_or_default();
    let (alive_entries, dead): (Vec<_>, Vec<_>) =
        entries.into_iter().partition(|entry| alive(entry.pid));
    if !dead.is_empty() {
        let _ = store.save_running(&alive_entries);
    }
    alive_entries.into_iter().map(|entry| entry.id).collect()
}

#[tauri::command]
pub async fn capture_hang_dump(
    id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<String> {
    let store = state.store.clone();
    let pid = running_pid(&store, &id).ok_or_else(|| {
        AppError::coded("notRunning", "Cette instance n’est pas en cours d’exécution")
    })?;
    let java = store
        .instance(&id)
        .ok()
        .and_then(|instance| java_of(&store, &instance));
    tauri::async_runtime::spawn_blocking(move || {
        capture(&store, &id, pid, java.as_deref()).map(|path| path.to_string_lossy().to_string())
    })
    .await
    .map_err(|error| AppError::new(error.to_string()))?
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    type Handle = *mut c_void;
    type Hwnd = *mut c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn CloseHandle(handle: Handle) -> i32;
        fn GetExitCodeProcess(handle: Handle, code: *mut u32) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            callback: unsafe extern "system" fn(Hwnd, isize) -> i32,
            param: isize,
        ) -> i32;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: Hwnd) -> i32;
        fn IsHungAppWindow(hwnd: Hwnd) -> i32;
    }

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;

    pub fn alive(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = unsafe { GetExitCodeProcess(handle, &mut code) } != 0;
        unsafe {
            CloseHandle(handle);
        }
        ok && code == STILL_ACTIVE
    }

    struct Search {
        pid: u32,
        hung: bool,
    }

    unsafe extern "system" fn visit(hwnd: Hwnd, param: isize) -> i32 {
        let search = &mut *(param as *mut Search);
        let mut owner = 0u32;
        GetWindowThreadProcessId(hwnd, &mut owner);
        if owner == search.pid && IsWindowVisible(hwnd) != 0 && IsHungAppWindow(hwnd) != 0 {
            search.hung = true;
            return 0;
        }
        1
    }

    pub fn hung(pid: u32) -> bool {
        let mut search = Search { pid, hung: false };
        unsafe {
            EnumWindows(visit, &mut search as *mut Search as isize);
        }
        search.hung
    }
}

#[cfg(test)]
mod tests {
    use super::tail_lines;

    #[test]
    fn keeps_only_the_last_lines_of_a_log() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("latest.log");
        std::fs::write(&path, "un\ndeux\ntrois\nquatre\n").unwrap();
        assert_eq!(tail_lines(&path, 2, 10_000), "trois\nquatre\n");
        assert_eq!(tail_lines(&path, 10, 10_000), "un\ndeux\ntrois\nquatre\n");
    }

    #[test]
    fn keeps_the_end_when_the_character_limit_is_reached() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("latest.log");
        std::fs::write(&path, "un\ndeux\ntrois\nquatre\n").unwrap();
        assert_eq!(tail_lines(&path, 10, 5), "atre\n");
    }

    #[test]
    fn missing_log_is_empty() {
        let directory = tempfile::tempdir().unwrap();
        assert!(tail_lines(&directory.path().join("absent.log"), 10, 100).is_empty());
    }
}
