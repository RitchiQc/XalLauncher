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

#[derive(Debug, Clone, Copy)]
pub struct GcSample {
    pub pause_ms: f64,
    pub reclaimed_mb: f64,
    pub heap_used_mb: Option<f64>,
    pub heap_max_mb: Option<f64>,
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
}

pub struct ScanOptions {
    pub instance_id: String,
    pub log_path: PathBuf,
    pub java_major: u64,
    pub cores: Option<usize>,
    pub heap_mb: u32,
    pub preset: String,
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

pub fn parse_sample(line: &str) -> Option<GcSample> {
    let trimmed = line.trim_end_matches(['\r', '\n']).trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains("[gc]") {
        return parse_unified(trimmed);
    }
    if (trimmed.contains("[GC") || trimmed.contains("[Full GC")) && trimmed.contains("secs") {
        return parse_legacy(trimmed);
    }
    None
}

struct GcAggregate {
    started: Instant,
    samples: u64,
    pause_total_ms: f64,
    pause_max_ms: f64,
    heap_used_mb: f64,
    heap_max_mb: f64,
    reclaimed_mb: f64,
}

impl GcAggregate {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            samples: 0,
            pause_total_ms: 0.0,
            pause_max_ms: 0.0,
            heap_used_mb: 0.0,
            heap_max_mb: 0.0,
            reclaimed_mb: 0.0,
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
        let (recommendation, reasons) = recommend(
            self.pause_max_ms,
            gc_time_percent,
            self.samples,
            options.java_major,
            options.cores,
            options.heap_mb,
            total_memory_mb(),
        );
        GcScanReport {
            instance_id: options.instance_id.clone(),
            preset: options.preset.clone(),
            samples: self.samples,
            pause_avg_ms,
            pause_max_ms: self.pause_max_ms,
            gc_time_percent,
            heap_used_mb: self.heap_used_mb,
            heap_max_mb: self.heap_max_mb,
            allocation_mb_per_min: self.allocation_mb_per_min(),
            elapsed_seconds: elapsed,
            confidence: confidence.to_string(),
            recommendation: recommendation.key().to_string(),
            reasons,
            running,
            updated_at: Utc::now(),
        }
    }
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

pub fn recommend(
    pause_max_ms: f64,
    gc_time_percent: f64,
    samples: u64,
    java_major: u64,
    cores: Option<usize>,
    heap_mb: u32,
    total_ram_mb: Option<u64>,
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
            GcPreset::G1,
            vec!["Pas encore assez de collectes pour conclure".to_string()],
        );
    }
    if pause_max_ms <= 50.0 && gc_time_percent <= 5.0 {
        return (
            GcPreset::G1,
            vec![
                format!("Pauses max {pause_max_ms:.0} ms"),
                format!("Temps GC {gc_time_percent:.1} % : G1 garde le meilleur débit"),
            ],
        );
    }
    if total_ram_mb.is_some_and(|total| total < u64::from(heap_mb) + 2048) {
        return (
            GcPreset::G1,
            vec![
                "Marge mémoire insuffisante pour un GC concurrent".to_string(),
                "Réduisez la RAM allouée ou libérez de la mémoire".to_string(),
            ],
        );
    }
    if cores.is_some_and(|cores| cores <= 4) {
        return (
            GcPreset::G1,
            vec![
                "4 cœurs ou moins : un GC concurrent manquerait de CPU".to_string(),
                format!("Pauses max {pause_max_ms:.0} ms"),
            ],
        );
    }
    let (preset, label) = if java_major >= 21 {
        (GcPreset::ZgcGenerational, "ZGC générationnel")
    } else {
        (GcPreset::Zgc, "ZGC")
    };
    (
        preset,
        vec![
            format!("Pauses max {pause_max_ms:.0} ms"),
            format!("Temps GC {gc_time_percent:.1} % du temps de jeu"),
            format!("{label} réduit les pauses ; appliqué au prochain lancement"),
        ],
    )
}

#[cfg(windows)]
fn total_memory_mb() -> Option<u64> {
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
fn total_memory_mb() -> Option<u64> {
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
        jvm.push(format!("-Xlog:gc:file={path}:time,uptime,level,tags"));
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
    std::thread::spawn(move || {
        let mut aggregate = GcAggregate::new();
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
    use super::{append_jvm_flags, confidence, parse_sample, recommend, GcPreset};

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
        let zgc = parse_sample("[1.234s][info][gc] GC(4) Pause Mark Start 0.023ms")
            .expect("pause ZGC reconnue");
        assert!((zgc.pause_ms - 0.023).abs() < f64::EPSILON);
        assert!(zgc.heap_used_mb.is_none());

        let shenandoah = parse_sample("[9.876s][info][gc] GC(7) Pause Final Mark 1.204ms")
            .expect("pause Shenandoah reconnue");
        assert!((shenandoah.pause_ms - 1.204).abs() < f64::EPSILON);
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
    fn recommends_g1_when_pauses_stay_small() {
        let (preset, reasons) = recommend(32.0, 2.5, 12, 21, Some(8), 6144, Some(32768));
        assert_eq!(preset, GcPreset::G1);
        assert!(reasons.iter().any(|reason| reason.contains("débit")));
    }

    #[test]
    fn recommends_low_pause_gc_when_java_allows_it() {
        let (preset, reasons) = recommend(310.0, 12.0, 30, 21, Some(8), 6144, Some(32768));
        assert_eq!(preset, GcPreset::ZgcGenerational);
        assert!(reasons.iter().any(|reason| reason.contains("Pauses")));

        let (legacy, _) = recommend(310.0, 12.0, 30, 17, Some(8), 6144, Some(32768));
        assert_eq!(legacy, GcPreset::Zgc);
    }

    #[test]
    fn keeps_g1_without_cpu_or_memory_headroom() {
        let (low_cores, reasons) = recommend(310.0, 12.0, 30, 21, Some(4), 6144, Some(32768));
        assert_eq!(low_cores, GcPreset::G1);
        assert!(reasons.iter().any(|reason| reason.contains("cœurs")));

        let (low_ram, _) = recommend(310.0, 12.0, 30, 21, Some(8), 6144, Some(7168));
        assert_eq!(low_ram, GcPreset::G1);

        let (old_java, _) = recommend(310.0, 12.0, 30, 8, Some(8), 4096, Some(32768));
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
        assert!(jvm[0].starts_with("-Xlog:gc:file=C:/game/logs/xal-gc.log"));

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
