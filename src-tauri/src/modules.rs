use crate::error::{AppError, Result};
use crate::models::ModuleState;

const LARGE_HEAP_MB: u32 = 12_288;

const COMMON_FLAGS: &[&str] = &[
    "-XX:+ParallelRefProcEnabled",
    "-XX:+AlwaysPreTouch",
];

const G1_STATIC_FLAGS: &[&str] = &[
    "-XX:+UseG1GC",
    "-XX:+UnlockExperimentalVMOptions",
    "-XX:MaxGCPauseMillis=200",
    "-XX:G1HeapWastePercent=5",
    "-XX:G1MixedGCCountTarget=4",
    "-XX:G1MixedGCLiveThresholdPercent=90",
    "-XX:G1RSetUpdatingPauseTimePercent=5",
    "-XX:SurvivorRatio=32",
    "-XX:MaxTenuringThreshold=1",
    "-Dusing.aikars.flags=https://mcflags.emc.gs",
    "-Daikars.new.flags=true",
];

const GC_SELECTORS: &[&str] = &[
    "-XX:+UseG1GC",
    "-XX:+UseZGC",
    "-XX:+UseShenandoahGC",
    "-XX:+UseParallelGC",
    "-XX:+UseSerialGC",
    "-XX:+UseConcMarkSweepGC",
    "-XX:+UseEpsilonGC",
];

/// Flags gérés par le module performance : retirés puis réinjectés au lancement. Les deux
/// derniers ne sont plus injectés (ils bloquaient la libération de mémoire native des mods)
/// mais restent nettoyés s'ils traînent dans une configuration existante.
const MANAGED_FLAGS: &[&str] = &[
    "-XX:+ParallelRefProcEnabled",
    "-XX:+AlwaysPreTouch",
    "-XX:+DisableExplicitGC",
    "-XX:+PerfDisableSharedMem",
];

const MANAGED_PREFIXES: &[&str] = &[
    "-XX:G1",
    "-XX:Shenandoah",
    "-XX:MaxGCPauseMillis",
    "-XX:InitiatingHeapOccupancyPercent",
    "-XX:SurvivorRatio",
    "-XX:MaxTenuringThreshold",
    "-XX:+ZGenerational",
    "-XX:-ZGenerational",
    "-Dusing.aikars.flags=",
    "-Daikars.new.flags=",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcPreset {
    /// Choix automatique (règles Polyfrost/OneLauncher : ZGC sur les gros PC, sinon G1).
    Auto,
    G1,
    Zgc,
    ZgcGenerational,
    Shenandoah,
    ShenandoahGenerational,
}

impl GcPreset {
    pub fn from_key(key: &str) -> Self {
        match key.trim().to_ascii_lowercase().as_str() {
            "g1" => Self::G1,
            "zgc" => Self::Zgc,
            "zgc_generational" | "zgc-generational" => Self::ZgcGenerational,
            "shenandoah" => Self::Shenandoah,
            "shenandoah_generational" | "shenandoah-generational" => Self::ShenandoahGenerational,
            _ => Self::Auto,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::G1 => "g1",
            Self::Zgc => "zgc",
            Self::ZgcGenerational => "zgc_generational",
            Self::Shenandoah => "shenandoah",
            Self::ShenandoahGenerational => "shenandoah_generational",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatique",
            Self::G1 => "G1",
            Self::Zgc => "ZGC",
            Self::ZgcGenerational => "ZGC générationnel",
            Self::Shenandoah => "Shenandoah",
            Self::ShenandoahGenerational => "Shenandoah générationnel",
        }
    }

    pub fn minimum_java(self) -> u64 {
        match self {
            Self::Auto | Self::G1 => 8,
            Self::Zgc | Self::Shenandoah => 15,
            Self::ZgcGenerational => 21,
            Self::ShenandoahGenerational => 25,
        }
    }

    pub fn supported_by(self, java_major: u64) -> bool {
        java_major >= self.minimum_java()
    }

    pub fn ensure_supported(self, java_major: u64) -> Result<()> {
        if self.supported_by(java_major) {
            return Ok(());
        }
        Err(AppError::new(format!(
            "{} nécessite Java {} ou supérieur (Java {} sélectionné). Choisissez un autre Garbage Collector ou une version de Java plus récente.",
            self.label(),
            self.minimum_java(),
            java_major
        )))
    }
}

fn xmx_mb(jvm: &[String]) -> Option<u32> {
    let value = jvm
        .iter()
        .find_map(|argument| argument.strip_prefix("-Xmx"))?;
    let value = value.trim();
    let (number, suffix) = value.split_at(value.len().saturating_sub(1));
    if matches!(suffix.to_ascii_lowercase().as_str(), "k" | "m" | "g") {
        let number: f64 = number.parse().ok()?;
        let megabytes = match suffix.to_ascii_lowercase().as_str() {
            "g" => number * 1024.0,
            "k" => number / 1024.0,
            _ => number,
        };
        return Some(megabytes.round() as u32);
    }
    value
        .parse::<f64>()
        .ok()
        .map(|bytes| (bytes / 1_048_576.0).round() as u32)
}

fn is_managed(argument: &str) -> bool {
    GC_SELECTORS.contains(&argument)
        || MANAGED_FLAGS.contains(&argument)
        || MANAGED_PREFIXES
            .iter()
            .any(|prefix| argument.starts_with(prefix))
}

fn preset_flags(preset: GcPreset, java_major: u64, xmx_mb: Option<u32>) -> Vec<String> {
    let mut flags: Vec<String> = Vec::new();
    // `Auto` est résolu avant l'appel ; repli sûr sur G1.
    let preset = if preset == GcPreset::Auto { GcPreset::G1 } else { preset };
    match preset {
        GcPreset::G1 | GcPreset::Auto => {
            flags.extend(G1_STATIC_FLAGS.iter().map(|flag| (*flag).to_string()));
            flags.push("-XX:+ExplicitGCInvokesConcurrent".into());
            let large = xmx_mb.is_some_and(|megabytes| megabytes > LARGE_HEAP_MB);
            let (new_min, new_max, region, reserve, occupancy) = if large {
                (40, 50, "16M", 15, 20)
            } else {
                (30, 40, "8M", 20, 15)
            };
            flags.push(format!("-XX:G1NewSizePercent={new_min}"));
            flags.push(format!("-XX:G1MaxNewSizePercent={new_max}"));
            flags.push(format!("-XX:G1HeapRegionSize={region}"));
            flags.push(format!("-XX:G1ReservePercent={reserve}"));
            flags.push(format!("-XX:InitiatingHeapOccupancyPercent={occupancy}"));
        }
        GcPreset::Zgc => flags.push("-XX:+UseZGC".into()),
        GcPreset::ZgcGenerational => {
            flags.push("-XX:+UseZGC".into());
            if java_major < 23 {
                flags.push("-XX:+UnlockExperimentalVMOptions".into());
                flags.push("-XX:+ZGenerational".into());
            }
        }
        GcPreset::Shenandoah => {
            flags.push("-XX:+UseShenandoahGC".into());
            flags.push("-XX:ShenandoahGCHeuristics=adaptive".into());
        }
        GcPreset::ShenandoahGenerational => {
            flags.push("-XX:+UseShenandoahGC".into());
            flags.push("-XX:ShenandoahGCMode=generational".into());
        }
    }
    flags
}

const ZGC_MIN_JAVA: u64 = 21;
const ZGC_MIN_HEAP_MB: u32 = 8_192;
const ZGC_RAM_PER_HEAP: u64 = 3;
const ZGC_MIN_CORES: usize = 12;
const COMPACT_HEADERS_MIN_JAVA: u64 = 24;

/// Contexte matériel de la sélection automatique du GC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoGcContext {
    pub cores: usize,
    pub heap_mb: u32,
    pub total_ram_mb: u64,
    pub is_64_bit: bool,
}

pub fn auto_gc_context(heap_mb: u32) -> AutoGcContext {
    AutoGcContext {
        cores: crate::hardware::info().logical_cores,
        heap_mb,
        total_ram_mb: crate::gc_scan::total_memory_mb().unwrap_or(0),
        is_64_bit: cfg!(target_pointer_width = "64"),
    }
}

/// Règles Polyfrost (OneLauncher) : ZGC générationnel seulement avec Java 21+, 64 bits,
/// au moins 12 cœurs, un heap de 8 Go et une RAM totale d'au moins 3× le heap ; sinon G1.
pub fn resolve_auto(java_major: u64, context: AutoGcContext) -> (GcPreset, Vec<String>) {
    if java_major < ZGC_MIN_JAVA {
        return (
            GcPreset::G1,
            vec![format!("Java {java_major} < {ZGC_MIN_JAVA} : G1")],
        );
    }
    if !context.is_64_bit {
        return (GcPreset::G1, vec!["Java 32 bits : G1".to_string()]);
    }
    if context.cores < ZGC_MIN_CORES {
        return (
            GcPreset::G1,
            vec![format!("{} cœurs < {ZGC_MIN_CORES} : G1", context.cores)],
        );
    }
    if context.heap_mb < ZGC_MIN_HEAP_MB {
        return (
            GcPreset::G1,
            vec![format!("Heap {} Mo < {ZGC_MIN_HEAP_MB} Mo : G1", context.heap_mb)],
        );
    }
    if context.total_ram_mb / ZGC_RAM_PER_HEAP < u64::from(context.heap_mb) {
        return (
            GcPreset::G1,
            vec![format!(
                "RAM totale {} Mo < {ZGC_RAM_PER_HEAP}× le heap : G1",
                context.total_ram_mb
            )],
        );
    }
    (
        GcPreset::ZgcGenerational,
        vec![format!(
            "Java {java_major}, {} cœurs, heap {} Mo, RAM {} Mo : ZGC générationnel",
            context.cores, context.heap_mb, context.total_ram_mb
        )],
    )
}

/// Java requis par une version de Minecraft quand l'instance est en mode Automatique.
pub fn default_java_major(version_id: &str) -> u64 {
    let trimmed = version_id.trim();
    if let Some(rest) = trimmed.strip_prefix("1.") {
        let mut parts = rest.split('.');
        let minor: u32 = parts.next().and_then(|value| value.parse().ok()).unwrap_or(0);
        let patch: u32 = parts.next().and_then(|value| value.parse().ok()).unwrap_or(0);
        return match minor {
            21 => 21,
            20 => {
                if patch >= 5 {
                    21
                } else {
                    17
                }
            }
            18 | 19 => 17,
            17 => 16,
            _ => 8,
        };
    }
    25
}

/// Résolution du GC pour une instance (mode automatique ou preset explicite).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GcResolution {
    pub key: String,
    pub resolved: String,
    pub auto: bool,
    pub java_major: u64,
    pub reasons: Vec<String>,
}

pub fn resolve_for_instance(instance: &crate::models::Instance) -> GcResolution {
    let requested = GcPreset::from_key(&instance.modules.performance_gc);
    let java_major = instance
        .java_major
        .map(u64::from)
        .unwrap_or_else(|| default_java_major(&instance.version_id));
    let auto = requested == GcPreset::Auto;
    let (resolved, reasons) = if auto {
        resolve_auto(java_major, auto_gc_context(instance.memory_max))
    } else {
        (
            requested,
            vec![format!("{} sélectionné manuellement", requested.label())],
        )
    };
    GcResolution {
        key: requested.key().to_string(),
        resolved: resolved.key().to_string(),
        auto,
        java_major,
        reasons,
    }
}

#[tauri::command]
pub fn gc_resolution(id: String, state: tauri::State<'_, crate::AppState>) -> Result<GcResolution> {
    let instance = state.store.instance(&id)?;
    Ok(resolve_for_instance(&instance))
}

pub fn apply_performance_jvm(
    jvm: &mut Vec<String>,
    cores: Option<usize>,
    preset: GcPreset,
    java_major: u64,
) {
    // Un collector explicite dans les arguments de l'instance gagne (comme OneLauncher) :
    // on ne retire rien et on n'ajoute pas de sélection automatique.
    let custom_collector = jvm
        .iter()
        .any(|argument| GC_SELECTORS.contains(&argument.as_str()));
    if !custom_collector {
        jvm.retain(|argument| !is_managed(argument));
    }
    let heap = xmx_mb(jvm);
    let resolved = match preset {
        GcPreset::Auto => resolve_auto(java_major, auto_gc_context(heap.unwrap_or(0))).0,
        other => other,
    };
    let mut flags = if custom_collector {
        Vec::new()
    } else {
        preset_flags(resolved, java_major, heap)
    };
    if java_major >= COMPACT_HEADERS_MIN_JAVA && cfg!(target_pointer_width = "64") {
        if java_major == 24 {
            flags.push("-XX:+UnlockExperimentalVMOptions".into());
        }
        flags.push("-XX:+UseCompactObjectHeaders".into());
    }
    flags.extend(COMMON_FLAGS.iter().map(|flag| (*flag).to_string()));
    for flag in flags {
        if !jvm.contains(&flag) {
            jvm.push(flag);
        }
    }
    let xmx = jvm
        .iter()
        .find(|argument| argument.starts_with("-Xmx"))
        .cloned();
    if let Some(xmx) = xmx {
        if let Some(xms) = jvm.iter_mut().find(|argument| argument.starts_with("-Xms")) {
            *xms = xmx.replacen("-Xmx", "-Xms", 1);
        }
    }
    if let Some(cores) = cores {
        if !jvm
            .iter()
            .any(|argument| argument.starts_with("-XX:ActiveProcessorCount="))
        {
            jvm.push(format!("-XX:ActiveProcessorCount={cores}"));
        }
    }
}

pub fn performance_core_count() -> Option<usize> {
    #[cfg(windows)]
    {
        windows_tuning::performance_core_mask().map(|(_, cores)| cores)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn tune_process(pid: u32, modules: &ModuleState, cores: Option<usize>) {
    #[cfg(windows)]
    {
        if modules.performance {
            windows_tuning::tune(
                pid,
                modules.performance_priority,
                modules.performance_ecoqos,
                modules.performance_affinity && cores.is_some(),
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, modules, cores);
    }
}

#[cfg(windows)]
mod windows_tuning {
    use std::ffi::c_void;

    type Handle = *mut c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn CloseHandle(handle: Handle) -> i32;
        fn SetPriorityClass(handle: Handle, class: u32) -> i32;
        fn SetProcessAffinityMask(handle: Handle, mask: usize) -> i32;
        fn SetProcessInformation(handle: Handle, class: i32, info: *const c_void, size: u32)
            -> i32;
        fn GetLogicalProcessorInformationEx(
            relationship: u32,
            buffer: *mut c_void,
            length: *mut u32,
        ) -> i32;
    }

    const PROCESS_SET_INFORMATION: u32 = 0x0200;
    const PROCESS_SET_QUOTA: u32 = 0x0100;
    const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
    const HIGH_PRIORITY_CLASS: u32 = 0x0000_0080;
    const RELATION_PROCESSOR_CORE: u32 = 0;
    const PROCESS_POWER_THROTTLING: i32 = 4;
    const POWER_THROTTLING_VERSION: u32 = 1;
    const POWER_THROTTLING_EXECUTION_SPEED: u32 = 0x1;

    #[repr(C)]
    struct PowerThrottlingState {
        version: u32,
        control_mask: u32,
        state_mask: u32,
    }

    pub fn performance_core_mask() -> Option<(usize, usize)> {
        let mut length: u32 = 0;
        unsafe {
            GetLogicalProcessorInformationEx(
                RELATION_PROCESSOR_CORE,
                std::ptr::null_mut(),
                &mut length,
            );
        }
        if length == 0 {
            return None;
        }
        let capacity = length as usize;
        let mut storage = vec![0u64; (capacity + 7) / 8];
        let ok = unsafe {
            GetLogicalProcessorInformationEx(
                RELATION_PROCESSOR_CORE,
                storage.as_mut_ptr() as *mut c_void,
                &mut length,
            )
        };
        if ok == 0 {
            return None;
        }
        let buffer = unsafe { std::slice::from_raw_parts(storage.as_ptr() as *const u8, capacity) };

        let mut offset = 0usize;
        let mut max_efficiency = 0u8;
        let mut cores: Vec<(u8, u16, usize)> = Vec::new();
        while offset + 8 <= length as usize {
            let size =
                u32::from_ne_bytes(buffer.get(offset + 4..offset + 8)?.try_into().ok()?) as usize;
            if size < 8 || offset + size > length as usize {
                break;
            }
            let efficiency = *buffer.get(offset + 9)?;
            let group_count =
                u16::from_ne_bytes(buffer.get(offset + 30..offset + 32)?.try_into().ok()?);
            let first_mask =
                u64::from_ne_bytes(buffer.get(offset + 32..offset + 40)?.try_into().ok()?) as usize;
            max_efficiency = max_efficiency.max(efficiency);
            cores.push((efficiency, group_count, first_mask));
            offset += size;
        }

        let mut mask = 0usize;
        let mut core_count = 0usize;
        for (efficiency, group_count, first_mask) in cores {
            if efficiency == max_efficiency && group_count == 1 {
                mask |= first_mask;
                core_count += first_mask.count_ones() as usize;
            }
        }
        if mask == 0 {
            return None;
        }
        Some((mask, core_count.max(1)))
    }

    pub fn tune(pid: u32, priority: bool, ecoqos: bool, affinity: bool) {
        let handle = unsafe {
            OpenProcess(
                PROCESS_SET_INFORMATION | PROCESS_SET_QUOTA | PROCESS_QUERY_INFORMATION,
                0,
                pid,
            )
        };
        if handle.is_null() {
            return;
        }
        if priority {
            unsafe {
                SetPriorityClass(handle, HIGH_PRIORITY_CLASS);
            }
        }
        if ecoqos {
            let state = PowerThrottlingState {
                version: POWER_THROTTLING_VERSION,
                control_mask: POWER_THROTTLING_EXECUTION_SPEED,
                state_mask: 0,
            };
            unsafe {
                SetProcessInformation(
                    handle,
                    PROCESS_POWER_THROTTLING,
                    &state as *const _ as *const c_void,
                    std::mem::size_of::<PowerThrottlingState>() as u32,
                );
            }
        }
        if affinity {
            if let Some((mask, _)) = performance_core_mask() {
                unsafe {
                    SetProcessAffinityMask(handle, mask);
                }
            }
        }
        unsafe {
            CloseHandle(handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_performance_jvm, GcPreset};

    fn base_jvm(memory: &str) -> Vec<String> {
        vec!["-Xms512M".to_string(), format!("-Xmx{memory}")]
    }

    fn has(jvm: &[String], flag: &str) -> bool {
        jvm.iter().any(|argument| argument == flag)
    }

    fn count(jvm: &[String], flag: &str) -> usize {
        jvm.iter()
            .filter(|argument| argument.as_str() == flag)
            .count()
    }

    #[test]
    fn adds_aikar_flags_and_aligns_memory() {
        let mut jvm = base_jvm("4096M");
        apply_performance_jvm(&mut jvm, Some(8), GcPreset::G1, 21);
        assert!(has(&jvm, "-XX:+UseG1GC"));
        assert!(has(&jvm, "-XX:G1NewSizePercent=30"));
        assert!(has(&jvm, "-XX:G1HeapRegionSize=8M"));
        assert!(has(&jvm, "-Xms4096M"));
        assert!(has(&jvm, "-XX:ActiveProcessorCount=8"));
        assert_eq!(count(&jvm, "-XX:+UseG1GC"), 1);

        apply_performance_jvm(&mut jvm, Some(8), GcPreset::G1, 21);
        assert_eq!(count(&jvm, "-XX:+UseG1GC"), 1);
        assert_eq!(count(&jvm, "-XX:ActiveProcessorCount=8"), 1);
    }

    #[test]
    fn does_not_inject_native_memory_breaking_flags() {
        let mut jvm = base_jvm("8192M");
        jvm.push("-XX:+DisableExplicitGC".to_string());
        jvm.push("-XX:+PerfDisableSharedMem".to_string());
        apply_performance_jvm(&mut jvm, None, GcPreset::G1, 21);
        assert!(!has(&jvm, "-XX:+DisableExplicitGC"));
        assert!(!has(&jvm, "-XX:+PerfDisableSharedMem"));
        assert!(has(&jvm, "-XX:+AlwaysPreTouch"));
    }

    #[test]
    fn adapts_aikar_flags_above_twelve_gigabytes() {
        let mut jvm = base_jvm("16384M");
        apply_performance_jvm(&mut jvm, None, GcPreset::G1, 21);
        assert!(has(&jvm, "-XX:G1NewSizePercent=40"));
        assert!(has(&jvm, "-XX:G1MaxNewSizePercent=50"));
        assert!(has(&jvm, "-XX:G1HeapRegionSize=16M"));
        assert!(has(&jvm, "-XX:G1ReservePercent=15"));
        assert!(has(&jvm, "-XX:InitiatingHeapOccupancyPercent=20"));
    }

    #[test]
    fn applies_generational_zgc_only_before_java_23() {
        let mut jvm = base_jvm("4096M");
        apply_performance_jvm(&mut jvm, None, GcPreset::ZgcGenerational, 21);
        assert!(has(&jvm, "-XX:+UseZGC"));
        assert!(has(&jvm, "-XX:+ZGenerational"));
        assert!(!jvm.iter().any(|argument| argument.starts_with("-XX:G1")));

        let mut modern = base_jvm("4096M");
        apply_performance_jvm(&mut modern, None, GcPreset::ZgcGenerational, 25);
        assert!(has(&modern, "-XX:+UseZGC"));
        assert!(!has(&modern, "-XX:+ZGenerational"));
    }

    #[test]
    fn applies_shenandoah_presets() {
        let mut classic = base_jvm("4096M");
        apply_performance_jvm(&mut classic, None, GcPreset::Shenandoah, 17);
        assert!(has(&classic, "-XX:+UseShenandoahGC"));
        assert!(has(&classic, "-XX:ShenandoahGCHeuristics=adaptive"));
        assert!(!classic
            .iter()
            .any(|argument| argument.starts_with("-XX:G1")));

        let mut generational = base_jvm("4096M");
        apply_performance_jvm(
            &mut generational,
            None,
            GcPreset::ShenandoahGenerational,
            25,
        );
        assert!(has(&generational, "-XX:+UseShenandoahGC"));
        assert!(has(&generational, "-XX:ShenandoahGCMode=generational"));
        assert!(!generational
            .iter()
            .any(|argument| argument.starts_with("-XX:ShenandoahGCHeuristics")));
    }

    #[test]
    fn keeps_a_custom_collector_from_custom_arguments() {
        let mut jvm = vec![
            "-Xms4G".to_string(),
            "-Xmx4G".to_string(),
            "-XX:+UseSerialGC".to_string(),
            "-XX:G1NewSizePercent=30".to_string(),
            "-Dfile.encoding=UTF-8".to_string(),
        ];
        apply_performance_jvm(&mut jvm, None, GcPreset::Zgc, 21);
        assert!(has(&jvm, "-XX:+UseSerialGC"));
        assert!(!has(&jvm, "-XX:+UseZGC"));
        assert!(has(&jvm, "-Dfile.encoding=UTF-8"));
    }

    #[test]
    fn replaces_managed_gc_flags_when_no_collector_is_chosen() {
        let mut jvm = vec![
            "-Xms4G".to_string(),
            "-Xmx4G".to_string(),
            "-XX:G1NewSizePercent=30".to_string(),
            "-XX:MaxGCPauseMillis=150".to_string(),
            "-Dfile.encoding=UTF-8".to_string(),
        ];
        apply_performance_jvm(&mut jvm, None, GcPreset::Zgc, 21);
        assert!(has(&jvm, "-XX:+UseZGC"));
        assert!(!jvm.iter().any(|argument| argument.starts_with("-XX:G1")));
        assert!(!jvm
            .iter()
            .any(|argument| argument.starts_with("-XX:MaxGCPauseMillis")));
        assert!(has(&jvm, "-Dfile.encoding=UTF-8"));
        assert!(has(&jvm, "-Xms4G"));
    }

    #[test]
    fn resolves_auto_like_polyfrost() {
        let strong = super::AutoGcContext {
            cores: 16,
            heap_mb: 8192,
            total_ram_mb: 32_768,
            is_64_bit: true,
        };
        assert_eq!(super::resolve_auto(21, strong).0, GcPreset::ZgcGenerational);

        let low_cores = super::AutoGcContext {
            cores: 6,
            ..strong
        };
        assert_eq!(super::resolve_auto(21, low_cores).0, GcPreset::G1);

        let low_ram = super::AutoGcContext {
            total_ram_mb: 16_384,
            ..strong
        };
        assert_eq!(super::resolve_auto(21, low_ram).0, GcPreset::G1);

        let small_heap = super::AutoGcContext {
            heap_mb: 6144,
            ..strong
        };
        assert_eq!(super::resolve_auto(21, small_heap).0, GcPreset::G1);

        assert_eq!(super::resolve_auto(17, strong).0, GcPreset::G1);
        let short = super::AutoGcContext {
            is_64_bit: false,
            ..strong
        };
        assert_eq!(super::resolve_auto(21, short).0, GcPreset::G1);
    }

    #[test]
    fn resolves_auto_preset_when_applied_directly() {
        let mut jvm = base_jvm("4096M");
        apply_performance_jvm(&mut jvm, None, GcPreset::Auto, 21);
        assert!(
            has(&jvm, "-XX:+UseZGC") || has(&jvm, "-XX:+UseG1GC"),
            "Auto doit toujours choisir un collector"
        );
    }

    #[test]
    fn enables_compact_object_headers_on_recent_java() {
        let mut jvm = base_jvm("4096M");
        apply_performance_jvm(&mut jvm, None, GcPreset::G1, 24);
        if cfg!(target_pointer_width = "64") {
            assert!(has(&jvm, "-XX:+UseCompactObjectHeaders"));
            assert!(has(&jvm, "-XX:+UnlockExperimentalVMOptions"));
        }

        let mut old = base_jvm("4096M");
        apply_performance_jvm(&mut old, None, GcPreset::G1, 21);
        assert!(!has(&old, "-XX:+UseCompactObjectHeaders"));
    }

    #[test]
    fn blocks_presets_before_their_minimum_java() {
        assert!(GcPreset::G1.ensure_supported(8).is_ok());
        assert!(GcPreset::Zgc.ensure_supported(11).is_err());
        assert!(GcPreset::Zgc.ensure_supported(15).is_ok());
        assert!(GcPreset::ZgcGenerational.ensure_supported(17).is_err());
        assert!(GcPreset::ZgcGenerational.ensure_supported(21).is_ok());
        assert!(GcPreset::Shenandoah.ensure_supported(11).is_err());
        assert!(GcPreset::Shenandoah.ensure_supported(17).is_ok());
        assert!(GcPreset::ShenandoahGenerational
            .ensure_supported(21)
            .is_err());
        assert!(GcPreset::ShenandoahGenerational
            .ensure_supported(25)
            .is_ok());
    }

    #[test]
    fn unknown_keys_fall_back_to_auto() {
        assert_eq!(GcPreset::from_key(""), GcPreset::Auto);
        assert_eq!(GcPreset::from_key("parallel"), GcPreset::Auto);
        assert_eq!(GcPreset::from_key("auto"), GcPreset::Auto);
        assert_eq!(GcPreset::from_key("g1"), GcPreset::G1);
        assert_eq!(GcPreset::from_key("ZGC"), GcPreset::Zgc);
        assert_eq!(
            GcPreset::from_key("shenandoah-generational"),
            GcPreset::ShenandoahGenerational
        );
        assert_eq!(GcPreset::ZgcGenerational.key(), "zgc_generational");
    }
}
