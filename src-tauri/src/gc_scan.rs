use crate::error::Result;
use crate::modules::GcPreset;
use crate::store::Store;
use chrono::{DateTime, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const POLL_INTERVAL: Duration = Duration::from_millis(700);
const EMIT_INTERVAL: Duration = Duration::from_secs(3);
const HISTORY_LIMIT: usize = 12;

#[derive(Debug, Clone, Copy)]
pub struct GcSample {
    pub pause_ms: f64,
    pub reclaimed_mb: f64,
    pub heap_used_mb: Option<f64>,
    pub heap_max_mb: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GcScanSummary {
    pub preset: String,
    pub samples: u64,
    pub pause_avg_ms: f64,
    pub pause_max_ms: f64,
    pub gc_time_percent: f64,
    pub elapsed_seconds: u64,
    pub confidence: String,
    pub finished_at: DateTime<Utc>,
}

impl GcScanSummary {
    fn score(&self) -> f64 {
        self.pause_max_ms * 0.5 + self.gc_time_percent * 10.0
    }

    fn comparable(&self) -> bool {
        self.samples >= 5 && self.confidence != "faible"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GcScanReport {
    pub instance_id: String,
    pub preset: String,
    pub samples: u64,
    pub pause_avg_ms: f64,
    pub pause_max_ms: f64,
    pub gc_time_percent: f64,
    pub heap_used_mb: f64,
    pub heap_max_mb: f64,
    pub allocation_mb_per_min: Option<f64>,
    pub elapsed_seconds: u64,
    pub confidence: String,
    pub recommendation: String,
    pub reasons: Vec<String>,
    pub running: bool,
    pub updated_at: DateTime<Utc>,
    #[serde(default = "Utc::now")]
    pub started_at: DateTime<Utc>,
    #[serde(default)]
    pub history: Vec<GcScanSummary>,
    #[serde(default)]
    pub best_preset: Option<String>,
}

pub struct ScanOptions {
    pub instance_id: String,
    pub log_path: PathBuf,
    pub java_major: u64,
    pub cores: Option<usize>,
    pub heap_mb: u32,
    pub preset: String,
    /// La JVM utilisée embarque Shenandoah (runtime Temurin géré).
    pub shenandoah: bool,
}

fn heap_regex() -> &'static Regex {
    static HEAP: OnceLock<Regex> = OnceLock::new();
    HEAP.get_or_init(|| {
        Regex::new(r"(\d+(?:\.\d+)?)([KMG])->(\d+(?:\.\d+)?)([KMG])\((\d+(?:\.\d+)?)([KMG])\)")
            .expect("Expression régulière GC invalide")
    })
}

fn legacy_pause_regex() -> &'static Regex {
    static LEGACY: OnceLock<Regex> = OnceLock::new();
    LEGACY.get_or_init(|| {
        Regex::new(r"([0-9]+(?:[.,][0-9]+)?) secs").expect("Expression régulière GC invalide")
    })
}

fn megabytes(value: f64, unit: &str) -> f64 {
    match unit {
        "G" => value * 1024.0,
        "K" => value / 1024.0,
        _ => value,
    }
}

fn legacy_heap_regex() -> &'static Regex {
    static LEGACY_HEAP: OnceLock<Regex> = OnceLock::new();
    LEGACY_HEAP.get_or_init(|| {
        Regex::new(r"(\d+(?:\.\d+)?)([KMG])->(\d+(?:\.\d+)?)([KMG])->(\d+(?:\.\d+)?)([KMG])")
            .expect("Expression régulière GC invalide")
    })
}

fn heap_sizes(text: &str) -> (f64, Option<f64>, Option<f64>) {
    if let Some(capture) = heap_regex().captures(text) {
        let before = capture
            .get(1)
            .and_then(|value| value.as_str().parse::<f64>().ok())
            .unwrap_or(0.0);
        let before_unit = capture.get(2).map(|value| value.as_str()).unwrap_or("M");
        let after = capture
            .get(3)
            .and_then(|value| value.as_str().parse::<f64>().ok())
            .unwrap_or(0.0);
        let after_unit = capture.get(4).map(|value| value.as_str()).unwrap_or("M");
        let max = capture
            .get(5)
            .and_then(|value| value.as_str().parse::<f64>().ok())
            .unwrap_or(0.0);
        let max_unit = capture.get(6).map(|value| value.as_str()).unwrap_or("M");
        let before = megabytes(before, before_unit);
        let after = megabytes(after, after_unit);
        return (before - after, Some(after), Some(megabytes(max, max_unit)));
    }
    if let Some(capture) = legacy_heap_regex().captures(text) {
        let before = capture
            .get(1)
            .and_then(|value| value.as_str().parse::<f64>().ok())
            .unwrap_or(0.0);
        let before_unit = capture.get(2).map(|value| value.as_str()).unwrap_or("M");
        let after = capture
            .get(3)
            .and_then(|value| value.as_str().parse::<f64>().ok())
            .unwrap_or(0.0);
        let after_unit = capture.get(4).map(|value| value.as_str()).unwrap_or("M");
        let committed = capture
            .get(5)
            .and_then(|value| value.as_str().parse::<f64>().ok())
            .unwrap_or(0.0);
        let committed_unit = capture.get(6).map(|value| value.as_str()).unwrap_or("M");
        let before = megabytes(before, before_unit);
        let after = megabytes(after, after_unit);
        return (
            before - after,
            Some(after),
            Some(megabytes(committed, committed_unit)),
        );
    }
    (0.0, None, None)
}

fn cycle_heap_regex() -> &'static Regex {
    static CYCLE: OnceLock<Regex> = OnceLock::new();
    CYCLE.get_or_init(|| {
        Regex::new(
            r"(\d+(?:\.\d+)?)([KMG])\(\d+(?:\.\d+)?%\)->(\d+(?:\.\d+)?)([KMG])\((\d+(?:\.\d+)?)%\)",
        )
        .expect("Expression régulière GC invalide")
    })
}

/// Heap lu sur les lignes de cycle, qui ne contiennent pas de pause.
/// Shenandoah et G1 écrivent `12M->8M(256M)`, ZGC écrit `128M(25%)->64M(12%)`.
pub fn parse_heap(line: &str) -> Option<(f64, f64)> {
    let trimmed = line.trim_end_matches(['\r', '\n']).trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(capture) = cycle_heap_regex().captures(trimmed) {
        let value = capture.get(3)?.as_str().parse::<f64>().ok()?;
        let unit = capture.get(4).map(|part| part.as_str()).unwrap_or("M");
        let percent = capture.get(5)?.as_str().parse::<f64>().ok()?;
        let used = megabytes(value, unit);
        if percent <= 0.0 || used <= 0.0 {
            return None;
        }
        return Some((used, used / percent * 100.0));
    }
    let (_, used, max) = heap_sizes(trimmed);
    match (used, max) {
        (Some(used), Some(max)) if max > 0.0 && used > 0.0 => Some((used, max)),
        _ => None,
    }
}

fn capacity_regex() -> &'static Regex {
    static CAPACITY: OnceLock<Regex> = OnceLock::new();
    CAPACITY.get_or_init(|| {
        Regex::new(r"Max Capacity: (\d+(?:\.\d+)?)([KMG])")
            .expect("Expression régulière GC invalide")
    })
}

/// Capacité exacte du tas, écrite par ZGC dans `[gc,init] Max Capacity: 10240M`.
/// Plus fiable que la valeur déduite des pourcentages de cycle.
pub fn parse_capacity(line: &str) -> Option<f64> {
    let capture = capacity_regex().captures(line)?;
    let value = capture.get(1)?.as_str().parse::<f64>().ok()?;
    let unit = capture.get(2).map(|part| part.as_str()).unwrap_or("M");
    let megabytes = megabytes(value, unit);
    (megabytes > 0.0).then_some(megabytes)
}

fn trailing_milliseconds(text: &str) -> Option<f64> {
    let end = text.rfind("ms")?;
    text[..end]
        .split_whitespace()
        .last()?
        .replace(',', ".")
        .parse::<f64>()
        .ok()
}

fn parse_unified(line: &str) -> Option<GcSample> {
    let start = line.find("Pause ")?;
    let rest = &line[start..];
    let pause_ms = trailing_milliseconds(rest)?;
    let (reclaimed_mb, heap_used_mb, heap_max_mb) = heap_sizes(rest);
    Some(GcSample {
        pause_ms,
        reclaimed_mb,
        heap_used_mb,
        heap_max_mb,
    })
}

fn parse_legacy(line: &str) -> Option<GcSample> {
    let capture = legacy_pause_regex().captures(line)?;
    let seconds = capture
        .get(1)
        .map(|value| value.as_str().replace(',', "."))
        .and_then(|value| value.parse::<f64>().ok())?;
    let pause_ms = seconds * 1000.0;
    if pause_ms <= 0.0 || pause_ms > 600_000.0 {
        return None;
    }
    let (reclaimed_mb, heap_used_mb, heap_max_mb) = heap_sizes(line);
    Some(GcSample {
        pause_ms,
        reclaimed_mb,
        heap_used_mb,
        heap_max_mb,
    })
}

/// Reconnaît un champ de tags du log unifié contenant `gc` : `[gc]`,
/// `[gc,phases]`, `[gc,phases,start]`… Indispensable pour ZGC, qui journalise
/// ses pauses sous `[gc,phases]` et non sous `[gc]`.
fn has_gc_tag(line: &str) -> bool {
    let mut rest = line;
    while let Some(start) = rest.find('[') {
        let after = &rest[start + 1..];
        let Some(end) = after.find(']') else {
            return false;
        };
        if after[..end].split(',').any(|tag| tag.trim() == "gc") {
            return true;
        }
        rest = &after[end + 1..];
    }
    false
}

pub fn parse_sample(line: &str) -> Option<GcSample> {
    let trimmed = line.trim_end_matches(['\r', '\n']).trim();
    if trimmed.is_empty() {
        return None;
    }
    if has_gc_tag(trimmed) {
        return parse_unified(trimmed);
    }
    if (trimmed.contains("[GC") || trimmed.contains("[Full GC")) && trimmed.contains("secs") {
        return parse_legacy(trimmed);
    }
    None
}

struct GcAggregate {
    started: Instant,
    started_at: DateTime<Utc>,
    samples: u64,
    pause_total_ms: f64,
    pause_max_ms: f64,
    heap_used_mb: f64,
    heap_max_mb: f64,
    heap_capacity_mb: Option<f64>,
    reclaimed_mb: f64,
    history: Vec<GcScanSummary>,
}

impl GcAggregate {
    fn new(history: Vec<GcScanSummary>) -> Self {
        Self {
            started: Instant::now(),
            started_at: Utc::now(),
            samples: 0,
            pause_total_ms: 0.0,
            pause_max_ms: 0.0,
            heap_used_mb: 0.0,
            heap_max_mb: 0.0,
            heap_capacity_mb: None,
            reclaimed_mb: 0.0,
            history,
        }
    }

    fn push_heap(&mut self, used_mb: f64, max_mb: f64) {
        if used_mb > 0.0 {
            self.heap_used_mb = used_mb;
        }
        if max_mb > 0.0 {
            self.heap_max_mb = max_mb;
        }
    }

    fn push(&mut self, sample: &GcSample) {
        self.samples += 1;
        self.pause_total_ms += sample.pause_ms;
        self.pause_max_ms = self.pause_max_ms.max(sample.pause_ms);
        self.reclaimed_mb += sample.reclaimed_mb.max(0.0);
        if let Some(used) = sample.heap_used_mb {
            self.heap_used_mb = used;
        }
        if let Some(max) = sample.heap_max_mb {
            self.heap_max_mb = max;
        }
    }

    fn allocation_mb_per_min(&self) -> Option<f64> {
        let seconds = self.started.elapsed().as_secs_f64();
        if seconds < 10.0 {
            return None;
        }
        Some((self.heap_used_mb + self.reclaimed_mb) / seconds * 60.0)
    }

    fn report(&self, options: &ScanOptions, running: bool) -> GcScanReport {
        let elapsed = self.started.elapsed().as_secs();
        let pause_avg_ms = if self.samples > 0 {
            self.pause_total_ms / self.samples as f64
        } else {
            0.0
        };
        let gc_time_percent = if elapsed > 0 {
            self.pause_total_ms / (elapsed as f64 * 1000.0) * 100.0
        } else {
            0.0
        };
        let confidence = confidence(elapsed, self.samples);
        let current = GcPreset::from_key(&options.preset);
        let (recommendation, reasons) = recommend(
            current,
            self.pause_max_ms,
            gc_time_percent,
            self.samples,
            options.java_major,
            options.cores,
            options.heap_mb,
            total_memory_mb(),
            options.shenandoah,
        );
        let mut history = self.history.clone();
        if self.samples > 0 {
            history.push(GcScanSummary {
                preset: current.key().to_string(),
                samples: self.samples,
                pause_avg_ms,
                pause_max_ms: self.pause_max_ms,
                gc_time_percent,
                elapsed_seconds: elapsed,
                confidence: confidence.to_string(),
                finished_at: Utc::now(),
            });
        }
        let history = normalize_history(history);
        let best_preset = history
            .iter()
            .find(|run| run.comparable())
            .map(|run| run.preset.clone());
        GcScanReport {
            instance_id: options.instance_id.clone(),
            preset: current.key().to_string(),
            samples: self.samples,
            pause_avg_ms,
            pause_max_ms: self.pause_max_ms,
            gc_time_percent,
            heap_used_mb: self.heap_used_mb,
            heap_max_mb: self.heap_capacity_mb.unwrap_or(self.heap_max_mb),
            allocation_mb_per_min: self.allocation_mb_per_min(),
            elapsed_seconds: elapsed,
            confidence: confidence.to_string(),
            recommendation: recommendation.key().to_string(),
            reasons,
            running,
            updated_at: Utc::now(),
            started_at: self.started_at,
            history,
            best_preset,
        }
    }
}

/// Garde les runs les plus récents (un par preset et par jour, 12 maximum) et
/// les classe du meilleur au moins bon pour la comparaison dans l'interface.
fn normalize_history(runs: Vec<GcScanSummary>) -> Vec<GcScanSummary> {
    let mut seen: Vec<String> = Vec::new();
    let mut kept: Vec<GcScanSummary> = Vec::new();
    for run in runs.into_iter().rev() {
        let key = format!("{}|{}", run.preset, run.finished_at.date_naive());
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        kept.push(run);
        if kept.len() >= HISTORY_LIMIT {
            break;
        }
    }
    kept.sort_by(|left, right| left.score().total_cmp(&right.score()));
    kept
}

/// Reprend l'historique du dernier rapport écrit et y ajoute la session
/// précédente elle-même, pour que la première comparaison soit utile même
/// juste après une mise à jour (anciens rapports sans historique).
fn load_history(store: &Store, instance_id: &str) -> Vec<GcScanSummary> {
    let Ok(bytes) = fs::read(report_path(store, instance_id)) else {
        return Vec::new();
    };
    let Ok(report) = serde_json::from_slice::<GcScanReport>(&bytes) else {
        return Vec::new();
    };
    let mut history = report.history;
    if report.samples >= 5 {
        history.push(GcScanSummary {
            preset: report.preset,
            samples: report.samples,
            pause_avg_ms: report.pause_avg_ms,
            pause_max_ms: report.pause_max_ms,
            gc_time_percent: report.gc_time_percent,
            elapsed_seconds: report.elapsed_seconds,
            confidence: report.confidence,
            finished_at: report.updated_at,
        });
    }
    normalize_history(history)
}

fn confidence(elapsed_seconds: u64, samples: u64) -> &'static str {
    if samples < 5 || elapsed_seconds < 60 {
        "faible"
    } else if elapsed_seconds < 300 {
        "moyenne"
    } else {
        "élevée"
    }
}

/// Formate une durée de pause : µs sous la milliseconde (ZGC), ms au-delà.
fn format_duration(ms: f64) -> String {
    if !ms.is_finite() || ms <= 0.0 {
        return "0 ms".to_string();
    }
    if ms < 1.0 {
        format!("{:.0} µs", ms * 1000.0)
    } else if ms < 10.0 {
        format!("{ms:.2} ms")
    } else {
        format!("{ms:.0} ms")
    }
}

/// Formate le temps GC : trois décimales sous 0,1 %, sinon une.
fn format_percent(percent: f64) -> String {
    if !percent.is_finite() || percent <= 0.0 {
        return "0 %".to_string();
    }
    if percent < 0.1 {
        format!("{percent:.3} %")
    } else {
        format!("{percent:.1} %")
    }
}

pub fn recommend(
    current: GcPreset,
    pause_max_ms: f64,
    gc_time_percent: f64,
    samples: u64,
    java_major: u64,
    cores: Option<usize>,
    heap_mb: u32,
    total_ram_mb: Option<u64>,
    shenandoah: bool,
) -> (GcPreset, Vec<String>) {
    if java_major < 15 {
        return (
            GcPreset::G1,
            vec![
                format!("Java {java_major} : seul G1 est disponible"),
                "ZGC et Shenandoah exigent Java 15 ou supérieur".to_string(),
            ],
        );
    }
    if samples < 5 {
        return (
            current,
            vec![
                "Pas encore assez de collectes pour conclure".to_string(),
                format!("{} reste sélectionné", current.label()),
            ],
        );
    }
    if pause_max_ms <= 50.0 && gc_time_percent <= 5.0 {
        return (
            current,
            vec![
                format!("Pauses max {}", format_duration(pause_max_ms)),
                format!(
                    "Temps GC {} : {} reste le meilleur choix",
                    format_percent(gc_time_percent),
                    current.label()
                ),
            ],
        );
    }
    let concurrent = matches!(
        current,
        GcPreset::Zgc
            | GcPreset::ZgcGenerational
            | GcPreset::Shenandoah
            | GcPreset::ShenandoahGenerational
    );
    if total_ram_mb.is_some_and(|total| total < u64::from(heap_mb) + 2048) {
        return (
            current,
            vec![
                "Marge mémoire insuffisante pour un GC concurrent".to_string(),
                "Réduisez la RAM allouée ou libérez de la mémoire".to_string(),
            ],
        );
    }
    if !concurrent && cores.is_some_and(|cores| cores <= 4) {
        return (
            GcPreset::G1,
            vec![
                "4 cœurs ou moins : un GC concurrent manquerait de CPU".to_string(),
                format!("Pauses max {}", format_duration(pause_max_ms)),
            ],
        );
    }
    if concurrent {
        return (
            current,
            vec![
                format!("Pauses max {}", format_duration(pause_max_ms)),
                format!(
                    "Temps GC {} du temps de jeu",
                    format_percent(gc_time_percent)
                ),
                format!(
                    "{} reste le GC concurrent le plus adapté ici",
                    current.label()
                ),
            ],
        );
    }
    let core_count = cores.unwrap_or(0);
    let (preset, label) = if java_major >= 21 && core_count >= 12 && heap_mb >= 8_192 {
        (GcPreset::ZgcGenerational, "ZGC générationnel")
    } else if shenandoah && java_major >= 25 {
        (GcPreset::ShenandoahGenerational, "Shenandoah générationnel")
    } else if shenandoah && java_major >= 15 {
        (GcPreset::Shenandoah, "Shenandoah")
    } else if java_major >= 21 {
        (GcPreset::ZgcGenerational, "ZGC générationnel")
    } else {
        (GcPreset::Zgc, "ZGC")
    };
    (
        preset,
        vec![
            format!("Pauses max {}", format_duration(pause_max_ms)),
            format!(
                "Temps GC {} du temps de jeu",
                format_percent(gc_time_percent)
            ),
            format!("{label} réduit les pauses ; appliqué au prochain lancement"),
        ],
    )
}

#[cfg(windows)]
pub(crate) fn total_memory_mb() -> Option<u64> {
    #[repr(C)]
    struct MemoryStatusEx {
        length: u32,
        memory_load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    }

    let mut status = MemoryStatusEx {
        length: std::mem::size_of::<MemoryStatusEx>() as u32,
        memory_load: 0,
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        total_virtual: 0,
        avail_virtual: 0,
        avail_extended_virtual: 0,
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    (ok != 0).then_some(status.total_phys / 1_048_576)
}

#[cfg(not(windows))]
pub(crate) fn total_memory_mb() -> Option<u64> {
    None
}

pub fn append_jvm_flags(jvm: &mut Vec<String>, java_major: u64, log_path: &Path) {
    if jvm
        .iter()
        .any(|argument| argument.starts_with("-Xlog") || argument.contains("PrintGC"))
    {
        return;
    }
    let path = log_path.to_string_lossy().replace('\\', "/");
    if java_major >= 9 {
        // `gc*` est indispensable : ZGC journalise ses pauses sous `[gc,phases]`
        // et un sélecteur `gc` seul ne retiendrait que le tagset exact `{gc}`.
        jvm.push(format!("-Xlog:gc*:file={path}:time,uptime,level,tags"));
    } else {
        jvm.push(format!("-Xloggc:{path}"));
        jvm.push("-XX:+PrintGCDetails".into());
        jvm.push("-XX:+PrintGCDateStamps".into());
    }
}

fn report_path(store: &Store, instance_id: &str) -> PathBuf {
    store
        .root()
        .join("scans")
        .join(format!("{instance_id}.json"))
}

fn write_report(store: &Store, report: &GcScanReport) {
    let path = report_path(store, &report.instance_id);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(content) = serde_json::to_vec_pretty(report) {
        let _ = fs::write(path, content);
    }
}

fn read_new(path: &Path, offset: &mut u64, pending: &mut String, aggregate: &mut GcAggregate) {
    let Ok(mut file) = fs::File::open(path) else {
        return;
    };
    if file.seek(SeekFrom::Start(*offset)).is_err() {
        return;
    }
    let mut chunk = String::new();
    if file.read_to_string(&mut chunk).is_err() {
        return;
    }
    *offset += chunk.len() as u64;
    pending.push_str(&chunk);
    let mut lines: Vec<&str> = pending.split('\n').collect();
    let rest = lines.pop().unwrap_or_default().to_string();
    for line in lines {
        if let Some(sample) = parse_sample(line) {
            aggregate.push(&sample);
        } else if let Some(capacity) = parse_capacity(line) {
            aggregate.heap_capacity_mb = Some(capacity);
        } else if let Some((used_mb, max_mb)) = parse_heap(line) {
            aggregate.push_heap(used_mb, max_mb);
        }
    }
    *pending = rest;
}

pub(crate) fn start(
    app: AppHandle,
    store: Store,
    processes: Arc<Mutex<HashMap<String, Arc<Mutex<Child>>>>>,
    options: ScanOptions,
) {
    let history = load_history(&store, &options.instance_id);
    std::thread::spawn(move || {
        let mut aggregate = GcAggregate::new(history);
        let mut offset = 0u64;
        let mut pending = String::new();
        let mut last_emit = Instant::now();
        loop {
            let alive = processes
                .lock()
                .map(|map| map.contains_key(&options.instance_id))
                .unwrap_or(false);
            read_new(&options.log_path, &mut offset, &mut pending, &mut aggregate);
            if last_emit.elapsed() >= EMIT_INTERVAL {
                let _ = app.emit("gc-scan", aggregate.report(&options, true));
                last_emit = Instant::now();
            }
            if !alive {
                read_new(&options.log_path, &mut offset, &mut pending, &mut aggregate);
                let report = aggregate.report(&options, false);
                write_report(&store, &report);
                let _ = app.emit("gc-scan", report);
                break;
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    });
}

#[tauri::command]
pub fn read_gc_scan(
    instance_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Option<GcScanReport>> {
    let path = report_path(&state.store, &instance_id);
    if !path.exists() {
        return Ok(None);
    }
    Ok(serde_json::from_slice(&fs::read(path)?).ok())
}

#[cfg(test)]
mod tests {
    use super::{
        append_jvm_flags, confidence, normalize_history, parse_capacity, parse_heap, parse_sample,
        recommend, GcPreset, GcScanReport, GcScanSummary,
    };
    use chrono::Utc;

    fn summary(
        preset: &str,
        pause_max_ms: f64,
        gc_time_percent: f64,
        samples: u64,
        days_ago: i64,
    ) -> GcScanSummary {
        GcScanSummary {
            preset: preset.to_string(),
            samples,
            pause_avg_ms: pause_max_ms / 4.0,
            pause_max_ms,
            gc_time_percent,
            elapsed_seconds: 600,
            confidence: if samples >= 5 { "moyenne" } else { "faible" }.to_string(),
            finished_at: Utc::now() - chrono::Duration::days(days_ago),
        }
    }

    #[test]
    fn parses_unified_g1_pause_lines() {
        let sample = parse_sample(
            "[2026-12-11T20:00:00.123+0100][12.345s][info][gc] GC(12) Pause Young (Normal) (G1 Evacuation Pause) 123M->45M(256M) 4.567ms",
        )
        .expect("ligne GC reconnue");
        assert!((sample.pause_ms - 4.567).abs() < f64::EPSILON);
        assert!((sample.reclaimed_mb - 78.0).abs() < 0.001);
        assert!((sample.heap_used_mb.unwrap() - 45.0).abs() < 0.001);
        assert!((sample.heap_max_mb.unwrap() - 256.0).abs() < 0.001);
    }

    #[test]
    fn parses_zgc_and_shenandoah_pauses_without_heap() {
        let zgc = parse_sample("[1.234s][info][gc,phases] GC(4) Pause Mark Start 0.023ms")
            .expect("pause ZGC reconnue");
        assert!((zgc.pause_ms - 0.023).abs() < f64::EPSILON);
        assert!(zgc.heap_used_mb.is_none());

        let shenandoah = parse_sample("[9.876s][info][gc] GC(7) Pause Final Mark 1.204ms")
            .expect("pause Shenandoah reconnue");
        assert!((shenandoah.pause_ms - 1.204).abs() < f64::EPSILON);
    }

    #[test]
    fn parses_zgc_generational_phase_lines() {
        let starts = parse_sample("[1.234s][info][gc,phases] GC(0) Pause Mark Start 0.015ms")
            .expect("pause Mark Start reconnue");
        assert!((starts.pause_ms - 0.015).abs() < f64::EPSILON);

        let ends = parse_sample("[1.245s][info][gc,phases] GC(0) Pause Mark End 0.017ms")
            .expect("pause Mark End reconnue");
        assert!((ends.pause_ms - 0.017).abs() < f64::EPSILON);

        let relocate = parse_sample("[1.260s][info][gc,phases] GC(0) Pause Relocate Start 0.011ms")
            .expect("pause Relocate Start reconnue");
        assert!((relocate.pause_ms - 0.011).abs() < f64::EPSILON);

        assert!(
            parse_sample("[1.270s][info][gc,phases,start] GC(0) Phase Mark Start 1234.567ms")
                .is_none()
        );
    }

    #[test]
    fn parses_java_8_legacy_pause_lines() {
        let sample = parse_sample(
            "2026-12-11T20:00:00.123+0100: 12.345: [GC pause (G1 Evacuation Pause) (young) 2048M->512M->1024M, 0.0045670 secs]",
        )
        .expect("ligne Java 8 reconnue");
        assert!((sample.pause_ms - 4.567).abs() < 0.01);
        assert!((sample.reclaimed_mb - 1536.0).abs() < 0.001);
    }

    #[test]
    fn ignores_unrelated_and_concurrent_lines() {
        assert!(parse_sample("").is_none());
        assert!(parse_sample("[12s][info][gc,heap] Heap region size: 8M").is_none());
        assert!(parse_sample("[12s][info][gc] Using G1").is_none());
        assert!(parse_sample("[12s][info][gc] GC(1) Concurrent Mark Cycle 10.123ms").is_none());
    }

    #[test]
    fn parses_zgc_cycle_heap_percentages() {
        let (used, max) = parse_heap(
            "[1.234s][info][gc] GC(0) Garbage Collection (Warmup) 1280M(25%)->640M(12%)",
        )
        .expect("heap ZGC reconnu");
        assert!((used - 640.0).abs() < 0.001);
        assert!((max - 640.0 / 0.12).abs() < 0.01);
        assert!(parse_heap("[2s][info][gc,start] GC(0) Pause Mark Start").is_none());
    }

    #[test]
    fn parses_shenandoah_and_legacy_cycle_heap_lines() {
        let (used, max) =
            parse_heap("[0.5s][info][gc] GC(1) Concurrent cleanup 12M->8M(256M) 1.2ms")
                .expect("heap Shenandoah reconnu");
        assert!((used - 8.0).abs() < 0.001);
        assert!((max - 256.0).abs() < 0.001);

        let (legacy_used, legacy_max) = parse_heap(
            "2026-12-11T20:00:00.123+0100: 12.345: [Full GC 2048M->512M->1024M, 0.4123456 secs]",
        )
        .expect("heap Java 8 reconnu");
        assert!((legacy_used - 512.0).abs() < 0.001);
        assert!((legacy_max - 1024.0).abs() < 0.001);
    }

    #[test]
    fn reads_zgc_max_capacity() {
        assert_eq!(
            parse_capacity("[0.009s][info][gc,init] Max Capacity: 10240M"),
            Some(10240.0)
        );
        assert_eq!(
            parse_capacity("[4.481s][info][gc,heap     ] GC(0) Y: Max Capacity: 8192M(100%)"),
            Some(8192.0)
        );
        assert!(
            parse_capacity("[1s][info][gc,phases   ] GC(0) Pause Mark Start 0.015ms").is_none()
        );
    }

    #[test]
    fn keeps_current_preset_when_pauses_are_already_short() {
        let (preset, reasons) =
            recommend(GcPreset::G1, 32.0, 2.5, 12, 21, Some(8), 6144, Some(32768), false);
        assert_eq!(preset, GcPreset::G1);
        assert!(reasons
            .iter()
            .any(|reason| reason.contains("reste le meilleur choix")));

        let (concurrent, concurrent_reasons) = recommend(
            GcPreset::ZgcGenerational,
            0.4,
            3.0,
            30,
            21,
            Some(8),
            6144,
            Some(32768),
            false,
        );
        assert_eq!(concurrent, GcPreset::ZgcGenerational);
        assert!(concurrent_reasons
            .iter()
            .any(|reason| reason.contains("reste le meilleur choix")));
    }

    #[test]
    fn keeps_concurrent_gc_instead_of_bouncing_back_to_g1() {
        let (preset, reasons) = recommend(
            GcPreset::ZgcGenerational,
            90.0,
            12.0,
            30,
            21,
            Some(8),
            6144,
            Some(32768),
            false,
        );
        assert_eq!(preset, GcPreset::ZgcGenerational);
        assert!(reasons.iter().any(|reason| reason.contains("concurrent")));
    }

    #[test]
    fn does_not_conclude_before_enough_collections() {
        let (preset, _) = recommend(
            GcPreset::Zgc,
            310.0,
            12.0,
            3,
            21,
            Some(8),
            6144,
            Some(32768),
            false,
        );
        assert_eq!(preset, GcPreset::Zgc);
    }

    #[test]
    fn formats_sub_millisecond_pauses_in_reasons() {
        let (preset, reasons) = recommend(
            GcPreset::G1,
            310.4,
            12.4,
            30,
            21,
            Some(8),
            6144,
            Some(32768),
            false,
        );
        assert_eq!(preset, GcPreset::ZgcGenerational);
        assert!(reasons.iter().any(|reason| reason == "Pauses max 310 ms"));
        assert!(reasons
            .iter()
            .any(|reason| reason.contains("Temps GC 12.4 %")));

        let (current, reasons) = recommend(
            GcPreset::ZgcGenerational,
            0.061,
            0.0012,
            405,
            25,
            Some(16),
            10240,
            Some(65217),
            false,
        );
        assert_eq!(current, GcPreset::ZgcGenerational);
        assert!(reasons.iter().any(|reason| reason == "Pauses max 61 µs"));
        assert!(reasons
            .iter()
            .any(|reason| reason.contains("Temps GC 0.001 %")));
    }

    #[test]
    fn history_is_capped_deduped_and_sorted() {
        let mut runs: Vec<GcScanSummary> = (1i64..=20)
            .map(|days| summary("g1", 200.0 + days as f64, 12.0, 20, days))
            .collect();
        runs.push(summary("zgc_generational", 2.0, 3.0, 30, 0));
        let history = normalize_history(runs);
        assert_eq!(history.len(), 12);
        assert_eq!(history[0].preset, "zgc_generational");
        assert!(history[0].score() <= history[1].score());
        assert_eq!(history.iter().filter(|run| run.preset == "g1").count(), 11);

        let deduped = normalize_history(vec![
            summary("g1", 300.0, 12.0, 20, 2),
            summary("g1", 120.0, 8.0, 20, 2),
        ]);
        assert_eq!(deduped.len(), 1);
        assert!((deduped[0].pause_max_ms - 120.0).abs() < f64::EPSILON);
    }

    #[test]
    fn reads_legacy_reports_without_history_or_started_at() {
        let legacy = r#"{"instanceId":"i","preset":"g1","samples":24,"pauseAvgMs":12.5,"pauseMaxMs":320.0,"gcTimePercent":11.2,"heapUsedMb":2048.0,"heapMaxMb":4096.0,"allocationMbPerMin":900.0,"elapsedSeconds":120,"confidence":"moyenne","recommendation":"zgc_generational","reasons":["x"],"running":false,"updatedAt":"2026-01-01T00:00:00Z"}"#;
        let report: GcScanReport =
            serde_json::from_str(legacy).expect("rapport hérité toujours lisible");
        assert_eq!(report.preset, "g1");
        assert!(report.history.is_empty());
        assert!(report.best_preset.is_none());
    }

    #[test]
    fn recommends_low_pause_gc_when_java_allows_it() {
        let (preset, reasons) = recommend(
            GcPreset::G1,
            310.0,
            12.0,
            30,
            21,
            Some(8),
            6144,
            Some(32768),
            false,
        );
        assert_eq!(preset, GcPreset::ZgcGenerational);
        assert!(reasons.iter().any(|reason| reason.contains("Pauses")));

        let (legacy, _) = recommend(
            GcPreset::G1,
            310.0,
            12.0,
            30,
            17,
            Some(8),
            6144,
            Some(32768),
            false,
        );
        assert_eq!(legacy, GcPreset::Zgc);
    }

    #[test]
    fn recommends_shenandoah_on_modest_machines() {
        let (classic, reasons) = recommend(
            GcPreset::G1,
            310.0,
            12.0,
            30,
            17,
            Some(8),
            6144,
            Some(16384),
            true,
        );
        assert_eq!(classic, GcPreset::Shenandoah);
        assert!(reasons.iter().any(|reason| reason.contains("Shenandoah")));

        let (generational, _) = recommend(
            GcPreset::G1,
            310.0,
            12.0,
            30,
            25,
            Some(8),
            6144,
            Some(16384),
            true,
        );
        assert_eq!(generational, GcPreset::ShenandoahGenerational);

        // Sans Shenandoah dans la JVM, on garde ZGC comme avant.
        let (custom_jvm, _) = recommend(
            GcPreset::G1,
            310.0,
            12.0,
            30,
            17,
            Some(8),
            6144,
            Some(16384),
            false,
        );
        assert_eq!(custom_jvm, GcPreset::Zgc);
    }

    #[test]
    fn keeps_g1_without_cpu_or_memory_headroom() {
        let (low_cores, reasons) = recommend(
            GcPreset::G1,
            310.0,
            12.0,
            30,
            21,
            Some(4),
            6144,
            Some(32768),
            false,
        );
        assert_eq!(low_cores, GcPreset::G1);
        assert!(reasons.iter().any(|reason| reason.contains("cœurs")));

        let (low_ram, _) = recommend(GcPreset::G1, 310.0, 12.0, 30, 21, Some(8), 6144, Some(7168), false);
        assert_eq!(low_ram, GcPreset::G1);

        let (old_java, _) = recommend(GcPreset::G1, 310.0, 12.0, 30, 8, Some(8), 4096, Some(32768), false);
        assert_eq!(old_java, GcPreset::G1);
    }

    #[test]
    fn reports_confidence_from_duration_and_samples() {
        assert_eq!(confidence(30, 12), "faible");
        assert_eq!(confidence(120, 4), "faible");
        assert_eq!(confidence(120, 12), "moyenne");
        assert_eq!(confidence(360, 40), "élevée");
    }

    #[test]
    fn adds_gc_log_flags_unless_the_user_already_did() {
        let mut jvm = Vec::new();
        append_jvm_flags(
            &mut jvm,
            21,
            std::path::Path::new("C:/game/logs/xal-gc.log"),
        );
        assert_eq!(jvm.len(), 1);
        assert!(jvm[0].starts_with("-Xlog:gc*:file=C:/game/logs/xal-gc.log"));

        let mut legacy = Vec::new();
        append_jvm_flags(
            &mut legacy,
            8,
            std::path::Path::new("C:/game/logs/xal-gc.log"),
        );
        assert!(legacy.iter().any(|flag| flag == "-XX:+PrintGCDetails"));
        assert!(legacy.iter().any(|flag| flag.starts_with("-Xloggc:")));

        let mut custom = vec!["-Xlog:gc*:file=mon-log.txt".to_string()];
        append_jvm_flags(&mut custom, 21, std::path::Path::new("C:/x.log"));
        assert_eq!(custom.len(), 1);
    }
}
