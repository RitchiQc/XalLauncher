use serde::Serialize;
use std::process::{Command, Stdio};

/// Application connue pour écrire sa propre activité Discord (Rich Presence) ou pour
/// s'enregistrer comme jeu détecté : elle occupe alors le seul créneau d'activité que
/// Discord affiche, quel que soit le pid que nous envoyons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Competitor {
    pub name: String,
    pub process: String,
}

struct Known {
    process: &'static str,
    name: &'static str,
}

/// Liste volontairement courte et vérifiable : les launchers sans Rich Presence et les
/// overlay sans activité Discord n'y figurent pas. Medal est le cas le plus fréquent.
const KNOWN: &[Known] = &[
    Known {
        process: "medal.exe",
        name: "Medal",
    },
    Known {
        process: "medalencoder.exe",
        name: "Medal",
    },
    Known {
        process: "curseforge.exe",
        name: "CurseForge",
    },
    Known {
        process: "overwolf.exe",
        name: "Overwolf",
    },
    Known {
        process: "modrinth app.exe",
        name: "Modrinth App",
    },
    Known {
        process: "gdlauncher.exe",
        name: "GDLauncher",
    },
    Known {
        process: "xmcl.exe",
        name: "XMCL",
    },
    Known {
        process: "prismlauncher.exe",
        name: "Prism Launcher",
    },
];

/// Retrouve l'application connue correspondant à un exécutable (comparaison insensible
/// à la casse, comme Windows).
pub fn known(process: &str) -> Option<&'static str> {
    KNOWN
        .iter()
        .find(|known| known.process.eq_ignore_ascii_case(process))
        .map(|known| known.name)
}

/// Applications concurrentes actuellement lancées, sans doublon par nom.
pub fn running() -> Vec<Competitor> {
    let mut found: Vec<Competitor> = Vec::new();
    for process in process_names() {
        let Some(name) = known(&process) else {
            continue;
        };
        if found.iter().any(|item| item.name == name) {
            continue;
        }
        found.push(Competitor {
            name: name.to_string(),
            process: process.to_ascii_lowercase(),
        });
    }
    found
}

#[cfg(windows)]
fn process_names() -> Vec<String> {
    use std::os::windows::process::CommandExt;
    /// Aucune fenêtre de console ne doit clignoter quand les paramètres s'ouvrent.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let mut command = Command::new("tasklist");
    command.args(["/FO", "CSV", "/NH"]);
    command.creation_flags(CREATE_NO_WINDOW);
    command.stdin(Stdio::null()).stderr(Stdio::null());
    let Ok(output) = command.output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(csv_first_field)
        .collect()
}

#[cfg(not(windows))]
fn process_names() -> Vec<String> {
    Vec::new()
}

/// Première colonne d'une ligne CSV de `tasklist` : `"medal.exe","1234",…`.
fn csv_first_field(line: &str) -> Option<String> {
    let rest = line.trim().strip_prefix('"')?;
    let end = rest.find('"')?;
    let name = &rest[..end];
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

/// Applications concurrentes détectées localement (aucune donnée ne quitte la machine).
#[tauri::command]
pub fn discord_competitors() -> Vec<Competitor> {
    running()
}

#[cfg(test)]
mod tests {
    use super::{csv_first_field, known};

    #[test]
    fn matches_known_rich_presence_apps_case_insensitively() {
        assert_eq!(known("Medal.exe"), Some("Medal"));
        assert_eq!(known("MEDAL.EXE"), Some("Medal"));
        assert_eq!(known("curseforge.exe"), Some("CurseForge"));
        assert_eq!(known("javaw.exe"), None);
        assert_eq!(known(""), None);
    }

    #[test]
    fn reads_the_executable_from_a_tasklist_line() {
        assert_eq!(
            csv_first_field("\"Medal.exe\",\"4242\",\"Console\",\"1\",\"120 000 K\"").as_deref(),
            Some("Medal.exe")
        );
        assert_eq!(csv_first_field(""), None);
        assert_eq!(csv_first_field("INFO: No tasks are running"), None);
    }
}
