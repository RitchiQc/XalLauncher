use crate::error::{AppError, Result};
use crate::models::{Instance, ModuleState};
use crate::options;
use crate::store::Store;
use std::fs;
use std::path::Path;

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
    G1,
    Zgc,
    ZgcGenerational,
    Shenandoah,
    ShenandoahGenerational,
}

impl GcPreset {
    pub fn from_key(key: &str) -> Self {
        match key.trim().to_ascii_lowercase().as_str() {
            "zgc" => Self::Zgc,
            "zgc_generational" | "zgc-generational" => Self::ZgcGenerational,
            "shenandoah" => Self::Shenandoah,
            "shenandoah_generational" | "shenandoah-generational" => Self::ShenandoahGenerational,
            _ => Self::G1,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::G1 => "g1",
            Self::Zgc => "zgc",
            Self::ZgcGenerational => "zgc_generational",
            Self::Shenandoah => "shenandoah",
            Self::ShenandoahGenerational => "shenandoah_generational",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::G1 => "G1",
            Self::Zgc => "ZGC",
            Self::ZgcGenerational => "ZGC générationnel",
            Self::Shenandoah => "Shenandoah",
            Self::ShenandoahGenerational => "Shenandoah générationnel",
        }
    }

    pub fn minimum_java(self) -> u64 {
        match self {
            Self::G1 => 8,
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
    match preset {
        GcPreset::G1 => {
            flags.extend(G1_STATIC_FLAGS.iter().map(|flag| (*flag).to_string()));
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

const PERFORMANCE_OPTIONS: &[(&str, &str)] = &[
    ("renderDistance", "8"),
    ("simulationDistance", "6"),
    ("graphicsMode", "0"),
    ("particles", "2"),
    ("entityShadows", "false"),
    ("biomeBlendRadius", "0"),
    ("mipmapLevels", "0"),
    ("enableVsync", "false"),
    ("maxFps", "260"),
    ("ao", "true"),
    ("renderClouds", "false"),
    ("cloudStatus", "0"),
    ("syncChunkWrites", "false"),
];

pub fn apply_performance_jvm(
    jvm: &mut Vec<String>,
    cores: Option<usize>,
    preset: GcPreset,
    java_major: u64,
) {
    jvm.retain(|argument| !is_managed(argument));
    let mut flags = preset_flags(preset, java_major, xmx_mb(jvm));
    flags.extend(COMMON_FLAGS.iter().map(|flag| (*flag).to_string()));
    for flag in flags {
        if !jvm.iter().any(|argument| argument == &flag) {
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

fn apply_performance_options(game_dir: &Path) -> Result<()> {
    let path = game_dir.join("options.txt");
    if !path.exists() {
        return Ok(());
    }
    options::backup_once(&path)?;
    let mut entries = options::read(&path)?;
    for (key, value) in PERFORMANCE_OPTIONS {
        if options::get(&entries, key).is_some() {
            options::set(&mut entries, key, (*value).to_string());
        }
    }
    options::write(&path, &entries)
}

fn prepare_options(game_dir: &Path, enabled: bool) -> Result<()> {
    let marker = game_dir.join(".xal-performance-options");
    if enabled {
        apply_performance_options(game_dir)?;
        fs::write(marker, b"1")?;
    } else if marker.exists() {
        options::restore(&game_dir.join("options.txt"))?;
        fs::remove_file(marker)?;
    }
    Ok(())
}

pub fn prepare(store: &Store, instance: &Instance) -> Result<()> {
    let game_dir = store.game_dir(&instance.id);
    let enabled = instance.modules.performance && instance.modules.performance_options;
    prepare_options(&game_dir, enabled)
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
    fn replaces_managed_gc_flags_from_custom_arguments() {
        let mut jvm = vec![
            "-Xms4G".to_string(),
            "-Xmx4G".to_string(),
            "-XX:+UseG1GC".to_string(),
            "-XX:+UseSerialGC".to_string(),
            "-XX:G1NewSizePercent=30".to_string(),
            "-XX:MaxGCPauseMillis=150".to_string(),
            "-Dfile.encoding=UTF-8".to_string(),
        ];
        apply_performance_jvm(&mut jvm, None, GcPreset::Zgc, 21);
        assert!(has(&jvm, "-XX:+UseZGC"));
        assert!(!has(&jvm, "-XX:+UseG1GC"));
        assert!(!has(&jvm, "-XX:+UseSerialGC"));
        assert!(!jvm.iter().any(|argument| argument.starts_with("-XX:G1")));
        assert!(!jvm
            .iter()
            .any(|argument| argument.starts_with("-XX:MaxGCPauseMillis")));
        assert!(has(&jvm, "-Dfile.encoding=UTF-8"));
        assert!(has(&jvm, "-Xms4G"));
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
    fn unknown_keys_fall_back_to_g1() {
        assert_eq!(GcPreset::from_key(""), GcPreset::G1);
        assert_eq!(GcPreset::from_key("parallel"), GcPreset::G1);
        assert_eq!(GcPreset::from_key("ZGC"), GcPreset::Zgc);
        assert_eq!(
            GcPreset::from_key("shenandoah-generational"),
            GcPreset::ShenandoahGenerational
        );
        assert_eq!(GcPreset::ZgcGenerational.key(), "zgc_generational");
    }
}
