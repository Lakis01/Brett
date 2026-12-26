//! Persistent, user-editable engine and preparation configuration.
//!
//! Settings live under the XDG config directory so database folders stay
//! untouched. The file is intentionally small and human-readable JSON.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::engine::EngineOptions;

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

/// Atomically write JSON configuration with `sync_all()` and a `.bak` fallback
/// copy of the previous valid file so upgrades, crashes, or interrupted saves
/// never leave a truncated settings file.
pub fn write_atomic_with_backup(path: &Path, content: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = append_suffix(path, &format!(".tmp.{}.{}", std::process::id(), nanos));
    {
        let mut file = fs::File::create(&tmp_path)
            .with_context(|| format!("creating temporary {}", tmp_path.display()))?;
        file.write_all(content.as_bytes())
            .with_context(|| format!("writing temporary {}", tmp_path.display()))?;
        let _ = file.sync_all();
    }
    if let Ok(existing) = fs::read_to_string(path)
        && !existing.trim().is_empty()
        && serde_json::from_str::<Value>(&existing).is_ok()
    {
        let bak_path = append_suffix(path, ".bak");
        let _ = fs::write(&bak_path, existing.as_bytes());
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err).with_context(|| format!("replacing {}", path.display()));
    }
    Ok(())
}

/// Read a JSON config file, automatically falling back to `<path>.bak` if the
/// primary file is missing, empty, or corrupted.
pub fn read_with_backup_json(path: &Path) -> Option<String> {
    let is_valid =
        |text: &str| !text.trim().is_empty() && serde_json::from_str::<Value>(text).is_ok();
    if let Ok(text) = fs::read_to_string(path)
        && is_valid(&text)
    {
        return Some(text);
    }
    let bak_path = append_suffix(path, ".bak");
    if let Ok(bak) = fs::read_to_string(&bak_path)
        && is_valid(&bak)
    {
        tracing::warn!(
            "recovered {} from backup {}",
            path.display(),
            bak_path.display()
        );
        return Some(bak);
    }
    None
}

/// Configuration for an individual local analysis engine (dynamically assigned hotkeys `1..=9`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineSlotConfig {
    pub path: Option<PathBuf>,
    pub label: Option<String>,
    pub threads: u32,
    pub hash_mb: u32,
    pub enabled: bool,
}

impl Default for EngineSlotConfig {
    fn default() -> Self {
        Self {
            path: None,
            label: None,
            threads: 1,
            hash_mb: 16,
            enabled: false,
        }
    }
}

/// Detected GPU / accelerator family used for neural-network engine sizing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuKind {
    None,
    Nvidia,
    Amd,
    Intel,
    Apple,
    Other,
}

impl GpuKind {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "CPU / unknown GPU",
            Self::Nvidia => "NVIDIA GPU",
            Self::Amd => "AMD GPU",
            Self::Intel => "Intel Iris/Arc iGPU",
            Self::Apple => "Apple GPU",
            Self::Other => "Discrete GPU",
        }
    }

    #[must_use]
    pub const fn has_discrete_vram(self) -> bool {
        matches!(self, Self::Nvidia | Self::Amd | Self::Apple)
    }
}

/// Detected host hardware limits used to bound and tailor engine presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemHardware {
    pub logical_cpus: u32,
    pub physical_cores: u32,
    pub total_ram_mb: u32,
    pub gpu_kind: GpuKind,
}

impl SystemHardware {
    /// Detect host logical threads, physical cores, total physical memory, and GPU family.
    #[must_use]
    pub fn detect() -> Self {
        let logical_cpus = std::thread::available_parallelism()
            .map(|n| u32::try_from(n.get()).unwrap_or(256))
            .unwrap_or(4)
            .max(1);
        let physical_cores = read_physical_cores()
            .unwrap_or_else(|| (logical_cpus / 2).max(1))
            .clamp(1, logical_cpus);
        let total_ram_mb = read_proc_meminfo_mb().unwrap_or(8192).max(256);
        let gpu_kind = detect_gpu_kind();
        Self {
            logical_cpus,
            physical_cores,
            total_ram_mb,
            gpu_kind,
        }
    }

    /// Parse `/proc/meminfo` `MemTotal` text into whole MiB.
    #[must_use]
    pub fn parse_meminfo_mb(text: &str) -> Option<u32> {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                let kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|tok| tok.parse::<u64>().ok())?;
                return u32::try_from(kb / 1024).ok().filter(|&mb| mb > 0);
            }
        }
        None
    }

    /// Parse `/proc/cpuinfo` into distinct physical core count `(physical id, core id)`.
    #[must_use]
    pub fn parse_cpuinfo_physical_cores(text: &str) -> Option<u32> {
        use std::collections::BTreeSet;
        let mut pairs: BTreeSet<(String, String)> = BTreeSet::new();
        let mut cur_phys = String::from("0");
        let mut cur_core: Option<String> = None;
        let mut cpu_cores_fallback: Option<u32> = None;

        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                if let Some(core) = cur_core.take() {
                    pairs.insert((cur_phys.clone(), core));
                }
                cur_phys = String::from("0");
                continue;
            }
            if let Some((key, val)) = trimmed.split_once(':') {
                let k = key.trim();
                let v = val.trim();
                if k == "physical id" {
                    cur_phys = v.to_string();
                } else if k == "core id" {
                    cur_core = Some(v.to_string());
                } else if k == "cpu cores"
                    && let Ok(n) = v.parse::<u32>()
                    && n > 0
                {
                    cpu_cores_fallback = Some(cpu_cores_fallback.map_or(n, |cur| cur.max(n)));
                }
            }
        }
        if let Some(core) = cur_core {
            pairs.insert((cur_phys, core));
        }
        if !pairs.is_empty() {
            return u32::try_from(pairs.len()).ok();
        }
        cpu_cores_fallback
    }

    #[must_use]
    pub fn max_threads(self) -> u32 {
        self.logical_cpus.clamp(1, 256)
    }

    /// Maximum safe UCI Hash ceiling leaving headroom for the OS and GUI.
    #[must_use]
    pub fn max_hash_mb(self) -> u32 {
        ((f64::from(self.total_ram_mb) * 0.88).round() as u32).clamp(256, 131_072)
    }
}

#[cfg(target_os = "linux")]
fn read_proc_meminfo_mb() -> Option<u32> {
    let text = fs::read_to_string("/proc/meminfo").ok()?;
    SystemHardware::parse_meminfo_mb(&text)
}

#[cfg(target_os = "macos")]
fn read_proc_meminfo_mb() -> Option<u32> {
    let out = std::process::Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let bytes = String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<u64>()
        .ok()?;
    u32::try_from(bytes / (1024 * 1024)).ok().filter(|&mb| mb > 0)
}

#[cfg(target_os = "windows")]
fn read_proc_meminfo_mb() -> Option<u32> {
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
    }
    let mut status = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    // SAFETY: `status` is properly initialized with `dw_length` set to its exact size.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 {
        return None;
    }
    u32::try_from(status.ull_total_phys / (1024 * 1024))
        .ok()
        .filter(|&mb| mb > 0)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn read_proc_meminfo_mb() -> Option<u32> {
    None
}

#[cfg(target_os = "linux")]
fn read_physical_cores() -> Option<u32> {
    let text = fs::read_to_string("/proc/cpuinfo").ok()?;
    SystemHardware::parse_cpuinfo_physical_cores(&text)
}

#[cfg(target_os = "macos")]
fn read_physical_cores() -> Option<u32> {
    let out = std::process::Command::new("sysctl")
        .args(["-n", "hw.physicalcpu"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|&n| n > 0)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn read_physical_cores() -> Option<u32> {
    None
}

#[cfg(target_os = "linux")]
fn detect_gpu_kind() -> GpuKind {
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return GpuKind::None;
    };
    let mut best = GpuKind::None;
    for entry in entries.flatten() {
        let vendor_path = entry.path().join("device").join("vendor");
        let Ok(vendor) = fs::read_to_string(vendor_path) else {
            continue;
        };
        let kind = match vendor.trim().to_ascii_lowercase().as_str() {
            "0x10de" => GpuKind::Nvidia,
            "0x1002" => GpuKind::Amd,
            "0x8086" => GpuKind::Intel,
            _ => GpuKind::Other,
        };
        best = match (best, kind) {
            (GpuKind::Nvidia, _) | (_, GpuKind::Nvidia) => GpuKind::Nvidia,
            (GpuKind::Amd, _) | (_, GpuKind::Amd) => GpuKind::Amd,
            (GpuKind::Intel, _) | (_, GpuKind::Intel) => GpuKind::Intel,
            (GpuKind::Other, _) | (_, GpuKind::Other) => GpuKind::Other,
            _ => GpuKind::None,
        };
    }
    best
}

#[cfg(target_os = "macos")]
fn detect_gpu_kind() -> GpuKind {
    if cfg!(target_arch = "aarch64") {
        GpuKind::Apple
    } else {
        GpuKind::Other
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn detect_gpu_kind() -> GpuKind {
    GpuKind::None
}

/// Engine compute architecture profile for smart multi-engine resource allocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineComputeProfile {
    /// Traditional CPU alpha-beta search (Stockfish, Berserk, Koivisto, Ethereal, ...).
    CpuAlphaBeta,
    /// GPU neural-net MCTS search (Leela Chess Zero / Lc0, Ceres) needing few CPU feeder
    /// threads and modest tree/NNCache RAM so CPU engines can keep physical cores + TT Hash.
    GpuNeural,
}

impl EngineComputeProfile {
    #[must_use]
    pub fn detect(path: &str, label: Option<&str>) -> Self {
        let file_stem = Path::new(path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(path)
            .to_ascii_lowercase();
        let label_lower = label.unwrap_or("").to_ascii_lowercase();
        if file_stem.contains("lc0")
            || file_stem.contains("leela")
            || file_stem.contains("ceres")
            || label_lower.contains("lc0")
            || label_lower.contains("leela")
            || label_lower.contains("ceres")
        {
            Self::GpuNeural
        } else {
            Self::CpuAlphaBeta
        }
    }
}

/// Largest power of two at most `mb`, clamped to `[16, 131_072]`.
#[must_use]
pub fn floor_power_of_two_mb(mb: u32) -> u32 {
    let clamped = mb.clamp(16, 131_072);
    1u32 << (31 - clamped.leading_zeros())
}

/// Hardware-scaled analysis presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnginePreset {
    Light,
    Balanced,
    Performance,
}

impl EnginePreset {
    pub const ALL: [Self; 3] = [Self::Light, Self::Balanced, Self::Performance];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }

    #[must_use]
    pub const fn config_value(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Balanced => "balanced",
            Self::Performance => "performance",
        }
    }

    #[must_use]
    pub fn from_config(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "light" => Some(Self::Light),
            "balanced" => Some(Self::Balanced),
            "performance" => Some(Self::Performance),
            _ => None,
        }
    }

    /// Compute `(threads, hash_mb)` tailored to `hw`, keeping Hash at a clean power of 2.
    #[must_use]
    pub fn compute(self, hw: SystemHardware) -> (u32, u32) {
        let max_t = hw.max_threads();
        let max_h = hw.max_hash_mb();
        match self {
            Self::Light => {
                let threads = (hw.logical_cpus / 4).clamp(1, max_t);
                let hash = floor_power_of_two_mb((hw.total_ram_mb / 16).clamp(64, 2048)).min(max_h);
                (threads, hash.max(16))
            }
            Self::Balanced => {
                let threads = (hw.logical_cpus / 2).clamp(1, max_t);
                let hash = floor_power_of_two_mb((hw.total_ram_mb / 6).clamp(128, 8192)).min(max_h);
                (threads, hash.max(16))
            }
            Self::Performance => {
                let threads = if hw.logical_cpus > 2 {
                    hw.logical_cpus - 2
                } else {
                    hw.logical_cpus
                }
                .clamp(1, max_t);
                let raw_hash = ((u64::from(hw.total_ram_mb) * 55) / 100) as u32;
                let hash = floor_power_of_two_mb(raw_hash.clamp(256, max_h)).min(max_h);
                (threads, hash.max(16))
            }
        }
    }

    /// Compute single-engine `(threads, hash_mb)` aware of CPU vs GPU-neural architecture.
    #[must_use]
    pub fn compute_for_profile(
        self,
        hw: SystemHardware,
        profile: EngineComputeProfile,
    ) -> (u32, u32) {
        match profile {
            EngineComputeProfile::CpuAlphaBeta => self.compute(hw),
            EngineComputeProfile::GpuNeural => {
                let max_t = hw.max_threads();
                let max_h = hw.max_hash_mb();
                let (threads, desired_hash) = match self {
                    EnginePreset::Light => (1, 64),
                    EnginePreset::Balanced => (if hw.logical_cpus <= 2 { 1 } else { 2 }, 256),
                    EnginePreset::Performance => {
                        let t = if hw.physical_cores >= 16 {
                            3
                        } else if hw.logical_cpus <= 2 {
                            1
                        } else {
                            2
                        };
                        let h = if hw.gpu_kind.has_discrete_vram() && hw.total_ram_mb >= 30_000 {
                            1024
                        } else if hw.total_ram_mb >= 16_000 {
                            512
                        } else {
                            256
                        };
                        (t, h)
                    }
                };
                (
                    threads.clamp(1, max_t),
                    floor_power_of_two_mb(desired_hash).min(max_h).max(16),
                )
            }
        }
    }

    /// Allocate `(slot_idx, threads, hash_mb)` across simultaneously active engines so
    /// heterogeneous setups (e.g. Lc0 GPU + Stockfish CPU) give each what it needs rather
    /// than oversubscribing CPU cores or giving Lc0 half of system RAM.
    #[must_use]
    pub fn allocate_for_slots(
        self,
        hw: SystemHardware,
        slots: &[(usize, EngineComputeProfile)],
    ) -> Vec<(usize, u32, u32)> {
        if slots.is_empty() {
            return Vec::new();
        }
        if slots.len() == 1 {
            let (idx, profile) = slots[0];
            let (t, h) = self.compute_for_profile(hw, profile);
            return vec![(idx, t, h)];
        }

        let (total_t_budget, total_h_budget) = self.compute(hw);
        let cpu_count = slots
            .iter()
            .filter(|(_, p)| *p == EngineComputeProfile::CpuAlphaBeta)
            .count() as u32;
        let gpu_count = slots.len() as u32 - cpu_count;

        let mut allocations: HashMap<usize, (u32, u32)> = HashMap::new();
        let mut used_t = 0u32;
        let mut used_h = 0u32;

        // Pass 1: Give GPU neural engines lean CPU feeder threads + right-sized NNCache/tree hash.
        for &(idx, profile) in slots {
            if profile == EngineComputeProfile::GpuNeural {
                let (mut gt, mut gh) =
                    self.compute_for_profile(hw, EngineComputeProfile::GpuNeural);
                if gpu_count > 1 {
                    gt = 1;
                    gh = floor_power_of_two_mb((gh / gpu_count).max(64));
                }
                if cpu_count > 0 && gt >= total_t_budget {
                    gt = 1;
                }
                used_t = used_t.saturating_add(gt);
                used_h = used_h.saturating_add(gh);
                allocations.insert(idx, (gt, gh));
            }
        }

        // Pass 2: Distribute remaining thread & hash budgets evenly across CPU alpha-beta engines.
        if cpu_count > 0 {
            let rem_t = total_t_budget.saturating_sub(used_t).max(cpu_count);
            let rem_h = total_h_budget.saturating_sub(used_h).max(cpu_count * 64);
            let base_t = (rem_t / cpu_count).max(1);
            let extra_t = rem_t % cpu_count;
            let per_h = floor_power_of_two_mb((rem_h / cpu_count).max(64))
                .min(hw.max_hash_mb())
                .max(16);
            let mut cpu_ordinal = 0u32;
            for &(idx, profile) in slots {
                if profile == EngineComputeProfile::CpuAlphaBeta {
                    let t = base_t + u32::from(cpu_ordinal < extra_t);
                    allocations.insert(idx, (t.min(hw.max_threads()), per_h));
                    cpu_ordinal += 1;
                }
            }
        }

        slots
            .iter()
            .map(|&(idx, _)| {
                let (t, h) = allocations.get(&idx).copied().unwrap_or((1, 64));
                (idx, t, h)
            })
            .collect()
    }
}

/// Depth/speed preset for Game Review.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReviewPreset {
    Fast,
    #[default]
    Balanced,
    Thorough,
    Custom,
}

impl ReviewPreset {
    pub const ALL: [Self; 4] = [Self::Fast, Self::Balanced, Self::Thorough, Self::Custom];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fast => "Fast",
            Self::Balanced => "Balanced",
            Self::Thorough => "Thorough",
            Self::Custom => "Custom",
        }
    }

    #[must_use]
    pub const fn tooltip(self) -> &'static str {
        match self {
            Self::Fast => "Quick overview (depth 14, fast turnaround)",
            Self::Balanced => "Recommended quality (depth 18 with key-moment deepening)",
            Self::Thorough => "Deep analysis (depth 22 with key-moment deepening)",
            Self::Custom => "Configure exact per-position time or depth limit",
        }
    }

    #[must_use]
    pub const fn config_value(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Balanced => "balanced",
            Self::Thorough => "thorough",
            Self::Custom => "custom",
        }
    }

    #[must_use]
    pub fn from_config(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "fast" => Self::Fast,
            "thorough" => Self::Thorough,
            "custom" => Self::Custom,
            _ => Self::Balanced,
        }
    }
}

impl EngineSlotConfig {
    pub fn resolved_path(&self, fallback: Option<PathBuf>) -> PathBuf {
        self.path
            .clone()
            .or(fallback)
            .unwrap_or_else(crate::engine::default_engine_path)
    }

    pub fn options(&self) -> EngineOptions {
        EngineOptions {
            threads: self.threads.clamp(1, 256),
            hash_mb: self.hash_mb.clamp(1, 131_072),
            syzygy_path: None,
        }
    }

    #[must_use]
    pub fn is_configured(&self, slot_idx: usize) -> bool {
        self.path
            .as_ref()
            .is_some_and(|p| !p.as_os_str().is_empty())
            || (slot_idx == 0 && self.enabled)
    }
}

/// Engine settings saved between Brett sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnginePrefs {
    /// Explicit executable path. `None` means use `BRETT_ENGINE` or built-in
    /// Stockfish default.
    pub path: Option<PathBuf>,
    pub threads: u32,
    pub hash_mb: u32,
    /// Whether locally analyzed positions are stored in the local SQLite cache.
    pub cache_engine_analysis: bool,
    /// Whether fine-grained Stockfish quality comparison is used to supersede entries.
    pub heuristic_supersede: bool,
    /// Configured local engine slots (arbitrarily many).
    pub engines: Vec<EngineSlotConfig>,
    /// Optional local Syzygy tablebase directory passed to UCI engines.
    pub syzygy_path: Option<PathBuf>,
}

impl Default for EnginePrefs {
    fn default() -> Self {
        Self {
            path: None,
            threads: 1,
            hash_mb: 16,
            cache_engine_analysis: true,
            heuristic_supersede: true,
            engines: vec![EngineSlotConfig {
                path: None,
                label: None,
                threads: 1,
                hash_mb: 16,
                enabled: true,
            }],
            syzygy_path: None,
        }
    }
}

impl EnginePrefs {
    pub fn new(
        path: Option<PathBuf>,
        threads: u32,
        hash_mb: u32,
        cache_engine_analysis: bool,
        heuristic_supersede: bool,
    ) -> Self {
        let engines = vec![EngineSlotConfig {
            path: path.clone(),
            label: None,
            threads,
            hash_mb,
            enabled: true,
        }];
        Self {
            path,
            threads,
            hash_mb,
            cache_engine_analysis,
            heuristic_supersede,
            engines,
            syzygy_path: None,
        }
    }

    pub fn resolved_path(&self) -> PathBuf {
        self.engines
            .first()
            .and_then(|slot| slot.path.clone())
            .or_else(|| self.path.clone())
            .unwrap_or_else(crate::engine::default_engine_path)
    }

    pub fn options(&self) -> EngineOptions {
        let mut opts = self.engines.first().map_or(
            EngineOptions {
                threads: self.threads.clamp(1, 256),
                hash_mb: self.hash_mb.clamp(1, 131_072),
                syzygy_path: None,
            },
            EngineSlotConfig::options,
        );
        opts.syzygy_path = self.syzygy_path.clone();
        opts
    }

    /// Parse a config file. Unknown or malformed fields fall back to defaults;
    /// the next save writes a clean file.
    pub fn from_json(text: &str) -> Self {
        let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let path = value
            .get("engine_path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        let threads = value
            .get("threads")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .clamp(1, 256) as u32;
        let hash_mb = value
            .get("hash_mb")
            .and_then(Value::as_u64)
            .unwrap_or(16)
            .clamp(1, 32_768) as u32;
        let cache_engine_analysis = value
            .get("cache_engine_analysis")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let heuristic_supersede = value
            .get("heuristic_supersede")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        let mut engines = Vec::new();
        if let Some(arr) = value.get("engines").and_then(Value::as_array) {
            for (i, item) in arr.iter().enumerate() {
                let p = item
                    .get("path")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .map(PathBuf::from);
                let label = item
                    .get("label")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let t = item
                    .get("threads")
                    .and_then(Value::as_u64)
                    .unwrap_or(1)
                    .clamp(1, 256) as u32;
                let h = item
                    .get("hash_mb")
                    .and_then(Value::as_u64)
                    .unwrap_or(16)
                    .clamp(1, 131_072) as u32;
                let en = item
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(i == 0);
                engines.push(EngineSlotConfig {
                    path: p,
                    label,
                    threads: t,
                    hash_mb: h,
                    enabled: en,
                });
            }
            // Trim trailing completely unconfigured placeholders migrated from the old fixed 3-slot schema.
            while engines.len() > 1 {
                let Some(last) = engines.last() else {
                    break;
                };
                if last.path.is_none() && last.label.is_none() && !last.enabled {
                    engines.pop();
                } else {
                    break;
                }
            }
        }
        if engines.is_empty() {
            engines.push(EngineSlotConfig {
                path: path.clone(),
                label: None,
                threads,
                hash_mb,
                enabled: true,
            });
        }

        let syzygy_path = value
            .get("syzygy_path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);

        Self {
            path,
            threads,
            hash_mb,
            cache_engine_analysis,
            heuristic_supersede,
            engines,
            syzygy_path,
        }
    }

    pub fn to_json(&self) -> String {
        let engines_json: Vec<Value> = self
            .engines
            .iter()
            .map(|e| {
                json!({
                    "path": e.path.as_ref().map(|path| path.display().to_string()),
                    "label": e.label,
                    "threads": e.threads,
                    "hash_mb": e.hash_mb,
                    "enabled": e.enabled,
                })
            })
            .collect();

        serde_json::to_string_pretty(&json!({
            "engine_path": self.path.as_ref().map(|path| path.display().to_string()),
            "threads": self.threads,
            "hash_mb": self.hash_mb,
            "cache_engine_analysis": self.cache_engine_analysis,
            "heuristic_supersede": self.heuristic_supersede,
            "engines": engines_json,
            "syzygy_path": self.syzygy_path.as_ref().map(|path| path.display().to_string()),
        }))
        .unwrap_or_default()
    }

    pub fn load() -> Self {
        config_path().map_or_else(Self::default, |path| Self::load_from(&path))
    }

    fn load_from(path: &std::path::Path) -> Self {
        match read_with_backup_json(path) {
            Some(text) => Self::from_json(&text),
            None => Self::default(),
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = config_path().context("no XDG config or HOME directory is available")?;
        self.save_to(&path)
    }

    fn save_to(&self, path: &std::path::Path) -> Result<()> {
        write_atomic_with_backup(path, &self.to_json())
    }
}

/// Which preparation panel is shown in the Player tree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrepMode {
    Classic,
    #[default]
    Smart,
}

impl PrepMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic Stats",
            Self::Smart => "Smart Predictor",
        }
    }

    pub fn config_value(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Smart => "smart",
        }
    }

    pub fn from_config(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "classic" => Self::Classic,
            _ => Self::Smart,
        }
    }
}

/// Reference-database settings for preparation. These live in a separate file
/// so a player database never needs to know about the reference corpus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparationPrefs {
    /// Reference PGN, SCID, or classic CBH database. `None` means use the
    /// current database prior with the visible fallback warning.
    pub reference_path: Option<PathBuf>,
    /// Optional correspondence database used as an automatic position
    /// reference in the Engine tab. `None` falls back to
    /// `BRETT_CORRESPONDENCE` or a conventional local path.
    pub correspondence_path: Option<PathBuf>,
    /// Whether the correspondence database should be loaded and shown in the
    /// Engine tab.
    pub correspondence_enabled: bool,
    /// Whether the reference database should be used when preparing.
    pub reference_enabled: bool,
    /// Half-width of the rating window in Elo.
    pub rating_band: u32,
    /// Explicit rating-scale mapping applied to the prepared player's average
    /// Elo before selecting the reference window. Negative values lower the
    /// target for an underrated corpus; positive values raise it.
    pub rating_offset: i32,
    /// The user's aliases in descending priority. The first name replaces
    /// `You` in preparation tags; the first matching name orients the board to
    /// that side when a game is opened.
    pub prep_player_names: Vec<String>,
    /// Whether online Chess.com tournaments should be excluded during preparation.
    pub exclude_chesscom: bool,
    /// Whether the prompt to download the correspondence reference has been dismissed.
    pub correspondence_download_dismissed: bool,
    /// Whether the startup prompt to pick a default opening book and reference
    /// database has been dismissed ("No & don't ask again").
    pub reference_setup_dismissed: bool,
    /// Whether online games are included in Smart preparation by default.
    /// The toggle is instant (no refetch); this only stores the default.
    pub prep_include_online: bool,
    /// Default preparation panel mode.
    pub prep_mode: PrepMode,
    /// Temporary disk cache for compiled preparation playerbases (enabled by default).
    pub prep_cache_enabled: bool,
    /// Expiry TTL in hours for cached preparation playerbases (default 72h = 3 days).
    pub prep_cache_ttl_hours: u32,
    /// Cache reverse-color repertoire exposure on disk (off by default; reverse
    /// color exposure warnings are disabled while off).
    pub prep_cache_reverse_color: bool,
    /// Expiry TTL in hours for cached reverse-color exposure (default 72h = 3 days).
    pub prep_reverse_cache_ttl_hours: u32,
    /// Online accounts per prepared player, keyed by canonical player key.
    pub prep_online_accounts:
        std::collections::HashMap<String, Vec<crate::players::PrepOnlineAccount>>,
}

impl Default for PreparationPrefs {
    fn default() -> Self {
        Self {
            reference_path: None,
            correspondence_path: None,
            correspondence_enabled: true,
            reference_enabled: true,
            rating_band: 200,
            rating_offset: 0,
            prep_player_names: Vec::new(),
            exclude_chesscom: false,
            correspondence_download_dismissed: false,
            reference_setup_dismissed: false,
            prep_include_online: true,
            prep_mode: PrepMode::default(),
            prep_cache_enabled: true,
            prep_cache_ttl_hours: 72,
            prep_cache_reverse_color: false,
            prep_reverse_cache_ttl_hours: 72,
            prep_online_accounts: std::collections::HashMap::new(),
        }
    }
}

impl PreparationPrefs {
    pub fn from_json(text: &str) -> Self {
        let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let reference_path = value
            .get("reference_path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        let correspondence_path = value
            .get("correspondence_path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        let correspondence_enabled = value
            .get("correspondence_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let reference_enabled = value
            .get("reference_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let rating_band = value
            .get("rating_band")
            .and_then(Value::as_u64)
            .unwrap_or(200)
            .clamp(25, 1_000) as u32;
        let rating_offset = value
            .get("rating_offset")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .clamp(-1_000, 1_000) as i32;
        let prep_player_names = value
            .get("prep_player_names")
            .and_then(Value::as_array)
            .map(|names| {
                names
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .take(100)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let exclude_chesscom = value
            .get("exclude_chesscom")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let correspondence_download_dismissed = value
            .get("correspondence_download_dismissed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let reference_setup_dismissed = value
            .get("reference_setup_dismissed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let prep_include_online = value
            .get("prep_include_online")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let prep_mode = value
            .get("prep_mode")
            .and_then(Value::as_str)
            .map(PrepMode::from_config)
            .unwrap_or_default();
        let prep_cache_enabled = value
            .get("prep_cache_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let prep_cache_ttl_hours = value
            .get("prep_cache_ttl_hours")
            .and_then(Value::as_u64)
            .unwrap_or(72)
            .clamp(1, 168) as u32;
        let prep_cache_reverse_color = value
            .get("prep_cache_reverse_color")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let prep_reverse_cache_ttl_hours = value
            .get("prep_reverse_cache_ttl_hours")
            .and_then(Value::as_u64)
            .unwrap_or(72)
            .clamp(1, 168) as u32;
        let prep_online_accounts = value
            .get("prep_online_accounts")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .map(|(key, accounts)| {
                        let accounts = accounts
                            .as_array()
                            .map(|items| {
                                items
                                    .iter()
                                    .filter_map(crate::players::PrepOnlineAccount::from_value)
                                    .take(20)
                                    .collect()
                            })
                            .unwrap_or_default();
                        (key.clone(), accounts)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            reference_path,
            correspondence_path,
            correspondence_enabled,
            reference_enabled,
            rating_band,
            rating_offset,
            prep_player_names,
            exclude_chesscom,
            correspondence_download_dismissed,
            reference_setup_dismissed,
            prep_include_online,
            prep_mode,
            prep_cache_enabled,
            prep_cache_ttl_hours,
            prep_cache_reverse_color,
            prep_reverse_cache_ttl_hours,
            prep_online_accounts,
        }
    }

    pub fn to_json(&self) -> String {
        let accounts: Value = self
            .prep_online_accounts
            .iter()
            .map(|(key, accounts)| {
                (
                    key.clone(),
                    Value::Array(accounts.iter().map(|account| account.to_value()).collect()),
                )
            })
            .collect::<serde_json::Map<String, Value>>()
            .into();
        serde_json::to_string_pretty(&json!({
            "reference_path": self.reference_path.as_ref().map(|path| path.display().to_string()),
            "correspondence_path": self.correspondence_path.as_ref().map(|path| path.display().to_string()),
            "correspondence_enabled": self.correspondence_enabled,
            "reference_enabled": self.reference_enabled,
            "rating_band": self.rating_band,
            "rating_offset": self.rating_offset,
            "prep_player_names": self.prep_player_names,
            "exclude_chesscom": self.exclude_chesscom,
            "correspondence_download_dismissed": self.correspondence_download_dismissed,
            "reference_setup_dismissed": self.reference_setup_dismissed,
            "prep_include_online": self.prep_include_online,
            "prep_mode": self.prep_mode.config_value(),
            "prep_cache_enabled": self.prep_cache_enabled,
            "prep_cache_ttl_hours": self.prep_cache_ttl_hours,
            "prep_cache_reverse_color": self.prep_cache_reverse_color,
            "prep_reverse_cache_ttl_hours": self.prep_reverse_cache_ttl_hours,
            "prep_online_accounts": accounts,
        }))
        .unwrap_or_default()
    }

    pub fn load() -> Self {
        preparation_path().map_or_else(Self::default, |path| Self::load_from(&path))
    }

    fn load_from(path: &std::path::Path) -> Self {
        match read_with_backup_json(path) {
            Some(text) => Self::from_json(&text),
            None => Self::default(),
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = preparation_path().context("no XDG config or HOME directory is available")?;
        self.save_to(&path)
    }

    fn save_to(&self, path: &std::path::Path) -> Result<()> {
        write_atomic_with_backup(path, &self.to_json())
    }
}

/// Which rating tag is preferred when a player has more than one rating.
///
/// The default order is Elo, then DWZ, then USCF. Choosing DWZ or USCF only
/// changes which source wins; the remaining sources still act as fallbacks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RatingPriority {
    #[default]
    Elo,
    Dwz,
    Uscf,
}

impl RatingPriority {
    pub fn label(self) -> &'static str {
        match self {
            Self::Elo => "Elo",
            Self::Dwz => "DWZ",
            Self::Uscf => "USCF",
        }
    }

    pub fn config_value(self) -> &'static str {
        match self {
            Self::Elo => "elo",
            Self::Dwz => "dwz",
            Self::Uscf => "uscf",
        }
    }

    pub fn from_config(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "dwz" => Self::Dwz,
            "uscf" => Self::Uscf,
            _ => Self::Elo,
        }
    }

    /// Rating tags in fallback order, together with the label shown for each.
    pub fn tags(self, color: crate::chess::Color) -> [(&'static str, &'static str); 3] {
        match (self, color) {
            (Self::Elo, crate::chess::Color::White) => [
                ("WhiteElo", "Elo"),
                ("WhiteDWZ", "DWZ"),
                ("WhiteUSCF", "USCF"),
            ],
            (Self::Elo, crate::chess::Color::Black) => [
                ("BlackElo", "Elo"),
                ("BlackDWZ", "DWZ"),
                ("BlackUSCF", "USCF"),
            ],
            (Self::Dwz, crate::chess::Color::White) => [
                ("WhiteDWZ", "DWZ"),
                ("WhiteElo", "Elo"),
                ("WhiteUSCF", "USCF"),
            ],
            (Self::Dwz, crate::chess::Color::Black) => [
                ("BlackDWZ", "DWZ"),
                ("BlackElo", "Elo"),
                ("BlackUSCF", "USCF"),
            ],
            (Self::Uscf, crate::chess::Color::White) => [
                ("WhiteUSCF", "USCF"),
                ("WhiteElo", "Elo"),
                ("WhiteDWZ", "DWZ"),
            ],
            (Self::Uscf, crate::chess::Color::Black) => [
                ("BlackUSCF", "USCF"),
                ("BlackElo", "Elo"),
                ("BlackDWZ", "DWZ"),
            ],
        }
    }
}

/// Portrait size used by the board strips and the selected-player header.
///
/// The Players list keeps a fixed small thumbnail so rows stay uniform.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PhotoSize {
    #[default]
    Small,
    Medium,
    Large,
}

impl PhotoSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
        }
    }

    /// Avatar edge length in logical pixels.
    pub fn pixels(self) -> f32 {
        match self {
            Self::Small => 38.0,
            Self::Medium => 54.0,
            Self::Large => 72.0,
        }
    }

    pub fn config_value(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    pub fn from_config(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "medium" => Self::Medium,
            "large" => Self::Large,
            _ => Self::Small,
        }
    }
}

/// Whether touch / 2-in-1 UI enhancements are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TouchMode {
    #[default]
    Auto,
    On,
    Off,
}

impl TouchMode {
    pub const ALL: [Self; 3] = [Self::Auto, Self::On, Self::Off];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (2-in-1)",
            Self::On => "Always on",
            Self::Off => "Off",
        }
    }

    pub fn config_value(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
        }
    }

    pub fn from_config(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "on" | "true" => Self::On,
            "off" | "false" => Self::Off,
            _ => Self::Auto,
        }
    }
}

/// Which championship lineage counts for the crown badge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChampionLineage {
    /// The uninterrupted classical line from Steinitz to the present.
    Classical,
    /// The classical line plus the FIDE knockout champions from 1999–2006.
    #[default]
    Fide,
}

impl ChampionLineage {
    pub const ALL: [Self; 2] = [Self::Fide, Self::Classical];

    pub fn label(self) -> &'static str {
        match self {
            Self::Classical => "Classical/PCA",
            Self::Fide => "FIDE/inclusive",
        }
    }

    pub fn config_value(self) -> &'static str {
        match self {
            Self::Classical => "classical",
            Self::Fide => "fide",
        }
    }

    pub fn from_config(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "classical" | "pca" => Self::Classical,
            _ => Self::Fide,
        }
    }
}

/// Display preferences that do not affect database contents.
/// Customizable font colors for the 9 game categories.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameCategoryColors {
    pub otb_classical: [u8; 3],
    pub otb_rapid: [u8; 3],
    pub otb_blitz: [u8; 3],
    pub online_classical: [u8; 3],
    pub online_rapid: [u8; 3],
    pub online_blitz: [u8; 3],
    pub online_bullet: [u8; 3],
    pub correspondence: [u8; 3],
    pub unknown: [u8; 3],
}

impl Default for GameCategoryColors {
    fn default() -> Self {
        Self {
            otb_classical: [0x7E, 0xD3, 0x8A],
            otb_rapid: [0x56, 0xB6, 0xC2],
            otb_blitz: [0x61, 0xAF, 0xEF],
            online_classical: [0xB4, 0x8E, 0xAD],
            online_rapid: [0xC6, 0x78, 0xDD],
            online_blitz: [0xE5, 0xC0, 0x7B],
            online_bullet: [0xE0, 0x6C, 0x75],
            correspondence: [0xD1, 0x9A, 0x66],
            unknown: [0xEC, 0xEF, 0xF4],
        }
    }
}

impl GameCategoryColors {
    pub fn color_for(&self, cat: crate::players::GameCategory) -> [u8; 3] {
        match cat {
            crate::players::GameCategory::OtbClassical => self.otb_classical,
            crate::players::GameCategory::OtbRapid => self.otb_rapid,
            crate::players::GameCategory::OtbBlitz => self.otb_blitz,
            crate::players::GameCategory::OnlineClassical => self.online_classical,
            crate::players::GameCategory::OnlineRapid => self.online_rapid,
            crate::players::GameCategory::OnlineBlitz => self.online_blitz,
            crate::players::GameCategory::OnlineBullet => self.online_bullet,
            crate::players::GameCategory::Correspondence => self.correspondence,
            crate::players::GameCategory::Unknown => self.unknown,
        }
    }

    pub fn set_color_for(&mut self, cat: crate::players::GameCategory, rgb: [u8; 3]) {
        match cat {
            crate::players::GameCategory::OtbClassical => self.otb_classical = rgb,
            crate::players::GameCategory::OtbRapid => self.otb_rapid = rgb,
            crate::players::GameCategory::OtbBlitz => self.otb_blitz = rgb,
            crate::players::GameCategory::OnlineClassical => self.online_classical = rgb,
            crate::players::GameCategory::OnlineRapid => self.online_rapid = rgb,
            crate::players::GameCategory::OnlineBlitz => self.online_blitz = rgb,
            crate::players::GameCategory::OnlineBullet => self.online_bullet = rgb,
            crate::players::GameCategory::Correspondence => self.correspondence = rgb,
            crate::players::GameCategory::Unknown => self.unknown = rgb,
        }
    }
}

fn rgb_to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

fn hex_to_rgb(hex: &str) -> Option<[u8; 3]> {
    let hex = hex.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BoardTheme {
    #[default]
    ClassicWood,
    Walnut,
    TournamentGreen,
    SlateBlue,
    Charcoal,
    Custom,
}

impl BoardTheme {
    pub const ALL: [Self; 6] = [
        Self::ClassicWood,
        Self::Walnut,
        Self::TournamentGreen,
        Self::SlateBlue,
        Self::Charcoal,
        Self::Custom,
    ];

    pub const PRESETS: [Self; 5] = [
        Self::ClassicWood,
        Self::Walnut,
        Self::TournamentGreen,
        Self::SlateBlue,
        Self::Charcoal,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ClassicWood => "Classic Wood",
            Self::Walnut => "Walnut",
            Self::TournamentGreen => "Tournament Green",
            Self::SlateBlue => "Slate Blue",
            Self::Charcoal => "Charcoal",
            Self::Custom => "Custom",
        }
    }

    pub fn config_value(self) -> &'static str {
        match self {
            Self::ClassicWood => "classic_wood",
            Self::Walnut => "walnut",
            Self::TournamentGreen => "tournament_green",
            Self::SlateBlue => "slate_blue",
            Self::Charcoal => "charcoal",
            Self::Custom => "custom",
        }
    }

    pub fn from_config(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "walnut" => Self::Walnut,
            "tournament_green" | "green" => Self::TournamentGreen,
            "slate_blue" | "slate" | "blue" => Self::SlateBlue,
            "charcoal" | "dark" => Self::Charcoal,
            "custom" => Self::Custom,
            _ => Self::ClassicWood,
        }
    }

    /// Returns `(light_rgb, dark_rgb)` for built-in themes (and Classic Wood fallback for Custom).
    pub const fn default_colors(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Self::ClassicWood | Self::Custom => ([0xDF, 0xCF, 0xB8], [0x9E, 0x7B, 0x56]),
            Self::Walnut => ([0xE6, 0xD3, 0xB3], [0x8C, 0x62, 0x39]),
            Self::TournamentGreen => ([0xEE, 0xEE, 0xD2], [0x76, 0x96, 0x56]),
            Self::SlateBlue => ([0xDE, 0xE3, 0xE6], [0x8C, 0xA2, 0xAD]),
            Self::Charcoal => ([0xC8, 0xCD, 0xD4], [0x5B, 0x64, 0x72]),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PieceSetChoice {
    #[default]
    Cburnett,
    CburnettWarm,
    CburnettHighContrast,
    CburnettBlueSteel,
    CustomFolder,
}

impl PieceSetChoice {
    pub const ALL: [Self; 5] = [
        Self::Cburnett,
        Self::CburnettWarm,
        Self::CburnettHighContrast,
        Self::CburnettBlueSteel,
        Self::CustomFolder,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cburnett => "Classic (cburnett)",
            Self::CburnettWarm => "Warm Ivory",
            Self::CburnettHighContrast => "High Contrast",
            Self::CburnettBlueSteel => "Blue Steel",
            Self::CustomFolder => "Custom folder…",
        }
    }

    pub fn config_value(self) -> &'static str {
        match self {
            Self::Cburnett => "cburnett",
            Self::CburnettWarm => "cburnett_warm",
            Self::CburnettHighContrast => "cburnett_high_contrast",
            Self::CburnettBlueSteel => "cburnett_blue_steel",
            Self::CustomFolder => "custom_folder",
        }
    }

    pub fn from_config(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "cburnett_warm" | "warm" => Self::CburnettWarm,
            "cburnett_high_contrast" | "high_contrast" => Self::CburnettHighContrast,
            "cburnett_blue_steel" | "blue_steel" => Self::CburnettBlueSteel,
            "custom_folder" | "custom" => Self::CustomFolder,
            _ => Self::Cburnett,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayPrefs {
    pub rating_priority: RatingPriority,
    /// Show every available rating (Elo, DWZ, USCF) instead of only the
    /// preferred one.
    pub show_all_ratings: bool,
    /// Engine-tab view: `local`, `cloud`, or `both`.
    pub engine_view: String,
    /// Re-analyze automatically when the position changes. Persisted so the
    /// checkbox keeps its last state across restarts.
    pub engine_auto: bool,
    /// Optional default opening-tree database shown in the Tree tab.
    pub opening_tree_path: String,
    /// Optional native opening book (`.bin`, `.ctg`, or `.abk`) shown in the
    /// Tree tab.
    pub opening_book_path: String,
    /// Folder of the last database opened or saved, used as the initial
    /// location for database pickers.
    pub last_database_dir: Option<PathBuf>,
    /// Folder of the last game exported for printing, used as the initial
    /// location for print exports.
    pub last_print_dir: Option<PathBuf>,
    /// Default database format when creating new databases or saving without an
    /// active format (`"2cbh"`, `"si4"`, `"cbh"`, `"pgn"`).
    pub default_database_format: String,
    /// Height in logical pixels of the Recent games box in the Prep panel.
    pub prep_recent_games_height: u32,
    /// Multi-section right panel layout toggle.
    pub multi_view: bool,
    /// Visible right-panel tab labels when `multi_view` is enabled.
    pub visible_tab_names: Vec<String>,
    /// Database paths kept open on the Open Databases shelf across sessions.
    pub open_shelf_paths: Vec<PathBuf>,
    /// Last TWIC weekly issue number fetched via Download from TWIC.
    pub last_twic_issue: Option<u32>,
    /// Last 15 loaded databases or opening books.
    pub recent_files: Vec<PathBuf>,
    /// Maximum number of recent preparation games shown for a position.
    pub prep_recent_limit: usize,
    /// Show PGN fields that are absent or empty. Hidden by default so a game
    /// only displays the information it actually contains.
    pub show_empty_pgn_tags: bool,
    /// Preview a move on the board when hovering it in the open game's move
    /// list. Other previews (tree, engine, references) are always enabled.
    pub hover_moves: bool,
    /// Hover dwell delay in milliseconds (`0..=2000`, default `500`) before
    /// game-list previews and player-list profile popovers activate.
    pub hover_preview_delay_ms: u32,
    /// Show player portraits in the board strips when a photo pack is present.
    pub show_player_photos: bool,
    /// Portrait size for board strips and the selected-player header.
    pub photo_size: PhotoSize,
    /// Championship lineage used for the world-champion crown.
    pub champion_lineage: ChampionLineage,
    /// Show the start/previous/next/end buttons. Keyboard navigation always
    /// remains available.
    pub show_nav_buttons: bool,
    /// Touch / 2-in-1 UI enhancements mode (`auto`, `on`, or `off`).
    pub touch_mode: TouchMode,
    /// Ask before explicitly navigating away from an edited game (`select_slot` / live open).
    pub confirm_leave_edited_game: bool,
    /// Show net material counter in the board player strips.
    pub show_material_counter: bool,
    /// Show a compact News & Upcoming Tournaments card on empty launch.
    pub show_news_on_launch: bool,
    /// Show the editable PGN-tags card above the move list.
    pub show_pgn_tags: bool,
    /// Expand the very-top game header card above the move list.
    pub header_card_expanded: bool,
    /// Expand the PGN-tags card body above the move list.
    pub pgn_tags_card_expanded: bool,
    /// Expand the Game review options/body in the Engine tab.
    pub review_panel_expanded: bool,
    /// Show the move annotations and comment editor card below the move list.
    pub show_annotations: bool,
    /// Show PGN clock times in the board strips when the game has clocks.
    pub show_clocks: bool,
    /// Show the vertical evaluation bar beside the board.
    pub engine_bar: bool,
    /// Show top engine suggestion moves as arrows on the board.
    pub show_engine_arrows: bool,
    /// Number of engine suggestion arrows to render on the board (`1..=3`).
    pub engine_arrow_count: u8,
    /// Skip leading opening-book moves when running game review.
    pub review_skip_book: bool,
    /// Send an OS-wide notification when a background game review completes.
    pub review_notify_os: bool,
    /// Minimum games in the local opening tree or Lichess Masters explorer to
    /// treat a move as book during review (`1..=100`).
    pub review_book_min_games: u32,
    /// Maximum plies from the start of the game that can be skipped as book
    /// during review (`4..=80`).
    pub review_book_max_plies: u32,
    /// Rolling recent window used for move-popularity trends in the Tree tab.
    pub trend_window: crate::recent::TrendWindow,
    /// Historical baseline period used for move-popularity trends.
    pub trend_baseline: crate::recent::TrendBaseline,
    /// Minimum dated games required in both windows at a position before
    /// showing a trend badge (`3..=200`).
    pub trend_min_games: u32,
    /// Corpus used to compute move-popularity trends.
    pub trend_source: crate::recent::TrendSource,
    /// Engine search limit mode: `infinite` (default), `depth`, or `time`.
    pub engine_limit_mode: String,
    /// Target depth when limit mode is `depth`.
    pub engine_depth: u32,
    /// Target milliseconds when limit mode is `time`.
    pub engine_time_ms: u64,
    /// Game review depth/time preset (`fast`, `balanced`, `thorough`, or `custom`).
    pub review_preset: ReviewPreset,
    /// Optional engine resource preset override exclusively for Game Review
    /// (`None` uses the active analysis engine's threads & hash).
    pub review_engine_preset: Option<EnginePreset>,
    /// Show estimated single-game Elo derived from ACPL in Game Review.
    pub review_show_estimated_elo: bool,
    /// When preparation is active, restrict the left game list to games where
    /// the opponent plays the facing colour. The chip offers Show all.
    pub prep_filter_facing_color: bool,
    /// Customizable game category font colors.
    pub category_colors: GameCategoryColors,
    /// Board square color theme preset or Custom.
    pub board_theme: BoardTheme,
    /// Custom or active light square RGB color.
    pub board_light_rgb: [u8; 3],
    /// Custom or active dark square RGB color.
    pub board_dark_rgb: [u8; 3],
    /// Show file (`a-h`) and rank (`1-8`) coordinates on the board.
    pub board_show_coords: bool,
    /// Active piece style or custom folder override.
    pub piece_set: PieceSetChoice,
    /// Folder containing `wK.png..bP.png` when `piece_set == CustomFolder`.
    pub custom_piece_set_dir: Option<String>,
    /// Global UI zoom percentage (`80..=160`, default `100`).
    pub ui_scale_percent: u16,
    /// Base font size percentage (`85..=150`, default `100`).
    pub font_scale_percent: u16,
}

impl Default for DisplayPrefs {
    fn default() -> Self {
        Self {
            rating_priority: RatingPriority::default(),
            show_all_ratings: false,
            engine_view: "both".to_string(),
            engine_auto: true,
            opening_tree_path: String::new(),
            opening_book_path: String::new(),
            last_database_dir: None,
            last_print_dir: None,
            default_database_format: "2cbh".to_string(),
            prep_recent_games_height: 260,
            multi_view: false,
            visible_tab_names: vec!["Moves".to_string()],
            open_shelf_paths: Vec::new(),
            last_twic_issue: None,
            recent_files: Vec::new(),
            prep_recent_limit: 10,
            show_empty_pgn_tags: false,
            hover_moves: false,
            hover_preview_delay_ms: 500,
            show_player_photos: true,
            photo_size: PhotoSize::default(),
            champion_lineage: ChampionLineage::default(),
            show_nav_buttons: false,
            touch_mode: TouchMode::default(),
            confirm_leave_edited_game: false,
            show_material_counter: true,
            show_news_on_launch: false,
            show_pgn_tags: true,
            header_card_expanded: true,
            pgn_tags_card_expanded: true,
            review_panel_expanded: false,
            show_annotations: false,
            show_clocks: true,
            engine_bar: true,
            show_engine_arrows: true,
            engine_arrow_count: 2,
            prep_filter_facing_color: true,
            category_colors: GameCategoryColors::default(),
            board_theme: BoardTheme::default(),
            board_light_rgb: BoardTheme::ClassicWood.default_colors().0,
            board_dark_rgb: BoardTheme::ClassicWood.default_colors().1,
            board_show_coords: true,
            piece_set: PieceSetChoice::default(),
            custom_piece_set_dir: None,
            ui_scale_percent: 100,
            font_scale_percent: 100,
            review_skip_book: true,
            review_notify_os: true,
            review_book_min_games: 3,
            review_book_max_plies: 30,
            trend_window: crate::recent::TrendWindow::default(),
            trend_baseline: crate::recent::TrendBaseline::default(),
            trend_min_games: 10,
            trend_source: crate::recent::TrendSource::default(),
            engine_limit_mode: "infinite".to_string(),
            engine_depth: 25,
            engine_time_ms: 1_500,
            review_preset: ReviewPreset::Balanced,
            review_engine_preset: None,
            review_show_estimated_elo: false,
        }
    }
}

impl DisplayPrefs {
    pub fn trend_config(&self) -> crate::recent::TrendConfig {
        crate::recent::TrendConfig {
            window: self.trend_window,
            baseline: self.trend_baseline,
            min_recent_games: self.trend_min_games.clamp(3, 200),
        }
    }

    pub fn from_json(text: &str) -> Self {
        let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let rating_priority = value
            .get("rating_priority")
            .and_then(Value::as_str)
            .map(RatingPriority::from_config)
            .unwrap_or_default();
        let show_all_ratings = value
            .get("show_all_ratings")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let engine_view = match value
            .get("engine_view")
            .and_then(Value::as_str)
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("local") => "local",
            Some("cloud") => "cloud",
            _ => "both",
        }
        .to_string();
        let engine_auto = value
            .get("engine_auto")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let opening_tree_path = value
            .get("opening_tree_path")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let opening_book_path = value
            .get("opening_book_path")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let last_database_dir = value
            .get("last_database_dir")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        let last_print_dir = value
            .get("last_print_dir")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        let default_database_format = match value
            .get("default_database_format")
            .and_then(Value::as_str)
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("si4" | "scid") => "si4",
            Some("cbh") => "cbh",
            Some("pgn") => "pgn",
            _ => "2cbh",
        }
        .to_string();
        let prep_recent_games_height = value
            .get("prep_recent_games_height")
            .and_then(Value::as_u64)
            .unwrap_or(260)
            .clamp(120, 900) as u32;
        let multi_view = value
            .get("multi_view")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let visible_tab_names = value
            .get("visible_tab_names")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .take(8)
                    .map(str::to_string)
                    .collect()
            })
            .filter(|v: &Vec<String>| !v.is_empty())
            .unwrap_or_else(|| vec!["Moves".to_string()]);
        let open_shelf_paths = value
            .get("open_shelf_paths")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|path| !path.is_empty())
                    .map(PathBuf::from)
                    .take(8)
                    .collect()
            })
            .unwrap_or_default();
        let last_twic_issue = value
            .get("last_twic_issue")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&v| v > 0);
        let recent_files = value
            .get("recent_files")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|path| !path.is_empty())
                    .map(PathBuf::from)
                    .take(15)
                    .collect()
            })
            .unwrap_or_default();
        let prep_recent_limit = value
            .get("prep_recent_limit")
            .and_then(Value::as_u64)
            .unwrap_or(10)
            .clamp(1, 100) as usize;
        let show_empty_pgn_tags = value
            .get("show_empty_pgn_tags")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let hover_moves = value
            .get("hover_moves")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let hover_preview_delay_ms = value
            .get("hover_preview_delay_ms")
            .and_then(Value::as_u64)
            .unwrap_or(500)
            .clamp(0, 2_000) as u32;
        let show_player_photos = value
            .get("show_player_photos")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let photo_size = value
            .get("photo_size")
            .and_then(Value::as_str)
            .map(PhotoSize::from_config)
            .unwrap_or_default();
        let champion_lineage = value
            .get("champion_lineage")
            .and_then(Value::as_str)
            .map(ChampionLineage::from_config)
            .unwrap_or_default();
        let show_nav_buttons = value
            .get("show_nav_buttons")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let touch_mode = value
            .get("touch_mode")
            .and_then(Value::as_str)
            .map(TouchMode::from_config)
            .unwrap_or_default();
        let confirm_leave_edited_game = value
            .get("confirm_leave_edited_game")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let show_material_counter = value
            .get("show_material_counter")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let show_news_on_launch = value
            .get("show_news_on_launch")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let show_pgn_tags = value
            .get("show_pgn_tags")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let header_card_expanded = value
            .get("header_card_expanded")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let pgn_tags_card_expanded = value
            .get("pgn_tags_card_expanded")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let review_panel_expanded = value
            .get("review_panel_expanded")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let show_annotations = value
            .get("show_annotations")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let show_clocks = value
            .get("show_clocks")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let engine_bar = value
            .get("engine_bar")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let show_engine_arrows = value
            .get("show_engine_arrows")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let engine_arrow_count = value
            .get("engine_arrow_count")
            .and_then(Value::as_u64)
            .unwrap_or(2)
            .clamp(1, 3) as u8;
        let review_skip_book = value
            .get("review_skip_book")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let review_notify_os = value
            .get("review_notify_os")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let review_book_min_games = value
            .get("review_book_min_games")
            .and_then(Value::as_u64)
            .unwrap_or(3)
            .clamp(1, 100) as u32;
        let review_book_max_plies = value
            .get("review_book_max_plies")
            .and_then(Value::as_u64)
            .unwrap_or(30)
            .clamp(4, 80) as u32;
        let trend_window = value
            .get("trend_window")
            .and_then(Value::as_str)
            .map(crate::recent::TrendWindow::from_config)
            .unwrap_or_default();
        let trend_baseline = value
            .get("trend_baseline")
            .and_then(Value::as_str)
            .map(crate::recent::TrendBaseline::from_config)
            .unwrap_or_default();
        let trend_min_games = value
            .get("trend_min_games")
            .and_then(Value::as_u64)
            .unwrap_or(10)
            .clamp(3, 200) as u32;
        let trend_source = value
            .get("trend_source")
            .and_then(Value::as_str)
            .map(crate::recent::TrendSource::from_config)
            .unwrap_or_default();
        let engine_limit_mode = value
            .get("engine_limit_mode")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("infinite")
            .to_string();
        let engine_depth = value
            .get("engine_depth")
            .and_then(Value::as_u64)
            .unwrap_or(25)
            .clamp(1, 100) as u32;
        let engine_time_ms = value
            .get("engine_time_ms")
            .and_then(Value::as_u64)
            .unwrap_or(1_500)
            .clamp(100, 60_000);
        let review_preset = value
            .get("review_preset")
            .and_then(Value::as_str)
            .map(ReviewPreset::from_config)
            .unwrap_or_default();
        let review_engine_preset = value
            .get("review_engine_preset")
            .and_then(Value::as_str)
            .and_then(EnginePreset::from_config);
        let review_show_estimated_elo = value
            .get("review_show_estimated_elo")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let prep_filter_facing_color = value
            .get("prep_filter_facing_color")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let mut category_colors = GameCategoryColors::default();
        if let Some(colors_obj) = value.get("category_colors") {
            let parse = |key: &str| {
                if let Some(s) = colors_obj.get(key).and_then(Value::as_str) {
                    hex_to_rgb(s)
                } else if let Some(arr) = colors_obj.get(key).and_then(Value::as_array) {
                    if arr.len() == 3 {
                        let r = arr[0].as_u64()? as u8;
                        let g = arr[1].as_u64()? as u8;
                        let b = arr[2].as_u64()? as u8;
                        Some([r, g, b])
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some(c) = parse("otb_classical") {
                category_colors.otb_classical = c;
            }
            if let Some(c) = parse("otb_rapid") {
                category_colors.otb_rapid = c;
            }
            if let Some(c) = parse("otb_blitz") {
                category_colors.otb_blitz = c;
            }
            if let Some(c) = parse("online_classical") {
                category_colors.online_classical = c;
            }
            if let Some(c) = parse("online_rapid") {
                category_colors.online_rapid = c;
            }
            if let Some(c) = parse("online_blitz") {
                category_colors.online_blitz = c;
            }
            if let Some(c) = parse("online_bullet") {
                category_colors.online_bullet = c;
            }
            if let Some(c) = parse("correspondence") {
                category_colors.correspondence = c;
            }
            if let Some(c) = parse("unknown") {
                category_colors.unknown = c;
            }
        }
        let board_theme = value
            .get("board_theme")
            .and_then(Value::as_str)
            .map(BoardTheme::from_config)
            .unwrap_or_default();
        let (default_light, default_dark) = board_theme.default_colors();
        let board_light_rgb = value
            .get("board_light_rgb")
            .and_then(Value::as_str)
            .and_then(hex_to_rgb)
            .unwrap_or(default_light);
        let board_dark_rgb = value
            .get("board_dark_rgb")
            .and_then(Value::as_str)
            .and_then(hex_to_rgb)
            .unwrap_or(default_dark);
        let board_show_coords = value
            .get("board_show_coords")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let piece_set = value
            .get("piece_set")
            .and_then(Value::as_str)
            .map(PieceSetChoice::from_config)
            .unwrap_or_default();
        let custom_piece_set_dir = value
            .get("custom_piece_set_dir")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let ui_scale_percent = value
            .get("ui_scale_percent")
            .and_then(Value::as_u64)
            .unwrap_or(100)
            .clamp(80, 160) as u16;
        let font_scale_percent = value
            .get("font_scale_percent")
            .and_then(Value::as_u64)
            .unwrap_or(100)
            .clamp(85, 150) as u16;
        Self {
            rating_priority,
            show_all_ratings,
            engine_view,
            engine_auto,
            opening_tree_path,
            opening_book_path,
            last_database_dir,
            last_print_dir,
            default_database_format,
            prep_recent_games_height,
            multi_view,
            visible_tab_names,
            open_shelf_paths,
            last_twic_issue,
            recent_files,
            prep_recent_limit,
            show_empty_pgn_tags,
            hover_moves,
            hover_preview_delay_ms,
            show_player_photos,
            photo_size,
            champion_lineage,
            show_nav_buttons,
            touch_mode,
            confirm_leave_edited_game,
            show_material_counter,
            show_news_on_launch,
            show_pgn_tags,
            header_card_expanded,
            pgn_tags_card_expanded,
            review_panel_expanded,
            show_annotations,
            show_clocks,
            engine_bar,
            show_engine_arrows,
            engine_arrow_count,
            review_skip_book,
            review_notify_os,
            review_book_min_games,
            review_book_max_plies,
            trend_window,
            trend_baseline,
            trend_min_games,
            trend_source,
            engine_limit_mode,
            engine_depth,
            engine_time_ms,
            review_preset,
            review_engine_preset,
            review_show_estimated_elo,
            prep_filter_facing_color,
            category_colors,
            board_theme,
            board_light_rgb,
            board_dark_rgb,
            board_show_coords,
            piece_set,
            custom_piece_set_dir,
            ui_scale_percent,
            font_scale_percent,
        }
    }

    pub fn to_json(&self) -> String {
        let mut map = serde_json::Map::new();
        map.insert(
            "rating_priority".to_string(),
            json!(self.rating_priority.config_value()),
        );
        map.insert("show_all_ratings".to_string(), json!(self.show_all_ratings));
        map.insert("engine_view".to_string(), json!(self.engine_view));
        map.insert("engine_auto".to_string(), json!(self.engine_auto));
        map.insert(
            "opening_tree_path".to_string(),
            json!(self.opening_tree_path),
        );
        map.insert(
            "opening_book_path".to_string(),
            json!(self.opening_book_path),
        );
        map.insert(
            "last_database_dir".to_string(),
            json!(
                self.last_database_dir
                    .as_ref()
                    .map(|path| path.display().to_string())
            ),
        );
        map.insert(
            "last_print_dir".to_string(),
            json!(
                self.last_print_dir
                    .as_ref()
                    .map(|path| path.display().to_string())
            ),
        );
        map.insert(
            "default_database_format".to_string(),
            json!(self.default_database_format),
        );
        map.insert(
            "prep_recent_games_height".to_string(),
            json!(self.prep_recent_games_height.clamp(120, 900)),
        );
        map.insert("multi_view".to_string(), json!(self.multi_view));
        map.insert(
            "visible_tab_names".to_string(),
            json!(self.visible_tab_names),
        );
        map.insert(
            "open_shelf_paths".to_string(),
            json!(
                self.open_shelf_paths
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>()
            ),
        );
        map.insert("last_twic_issue".to_string(), json!(self.last_twic_issue));
        map.insert(
            "recent_files".to_string(),
            json!(
                self.recent_files
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>()
            ),
        );
        map.insert(
            "prep_recent_limit".to_string(),
            json!(self.prep_recent_limit),
        );
        map.insert(
            "show_empty_pgn_tags".to_string(),
            json!(self.show_empty_pgn_tags),
        );
        map.insert("hover_moves".to_string(), json!(self.hover_moves));
        map.insert(
            "hover_preview_delay_ms".to_string(),
            json!(self.hover_preview_delay_ms.clamp(0, 2_000)),
        );
        map.insert(
            "show_player_photos".to_string(),
            json!(self.show_player_photos),
        );
        map.insert(
            "photo_size".to_string(),
            json!(self.photo_size.config_value()),
        );
        map.insert(
            "champion_lineage".to_string(),
            json!(self.champion_lineage.config_value()),
        );
        map.insert("show_nav_buttons".to_string(), json!(self.show_nav_buttons));
        map.insert(
            "touch_mode".to_string(),
            json!(self.touch_mode.config_value()),
        );
        map.insert(
            "confirm_leave_edited_game".to_string(),
            json!(self.confirm_leave_edited_game),
        );
        map.insert(
            "show_material_counter".to_string(),
            json!(self.show_material_counter),
        );
        map.insert(
            "show_news_on_launch".to_string(),
            json!(self.show_news_on_launch),
        );
        map.insert("show_pgn_tags".to_string(), json!(self.show_pgn_tags));
        map.insert(
            "header_card_expanded".to_string(),
            json!(self.header_card_expanded),
        );
        map.insert(
            "pgn_tags_card_expanded".to_string(),
            json!(self.pgn_tags_card_expanded),
        );
        map.insert(
            "review_panel_expanded".to_string(),
            json!(self.review_panel_expanded),
        );
        map.insert("show_annotations".to_string(), json!(self.show_annotations));
        map.insert("show_clocks".to_string(), json!(self.show_clocks));
        map.insert("engine_bar".to_string(), json!(self.engine_bar));
        map.insert(
            "show_engine_arrows".to_string(),
            json!(self.show_engine_arrows),
        );
        map.insert(
            "engine_arrow_count".to_string(),
            json!(self.engine_arrow_count.clamp(1, 3)),
        );
        map.insert("review_skip_book".to_string(), json!(self.review_skip_book));
        map.insert("review_notify_os".to_string(), json!(self.review_notify_os));
        map.insert(
            "review_book_min_games".to_string(),
            json!(self.review_book_min_games),
        );
        map.insert(
            "review_book_max_plies".to_string(),
            json!(self.review_book_max_plies),
        );
        map.insert(
            "trend_window".to_string(),
            json!(self.trend_window.config_value()),
        );
        map.insert(
            "trend_baseline".to_string(),
            json!(self.trend_baseline.config_value()),
        );
        map.insert("trend_min_games".to_string(), json!(self.trend_min_games));
        map.insert(
            "trend_source".to_string(),
            json!(self.trend_source.config_value()),
        );
        map.insert(
            "engine_limit_mode".to_string(),
            json!(self.engine_limit_mode),
        );
        map.insert("engine_depth".to_string(), json!(self.engine_depth));
        map.insert("engine_time_ms".to_string(), json!(self.engine_time_ms));
        map.insert(
            "review_preset".to_string(),
            json!(self.review_preset.config_value()),
        );
        if let Some(ep) = self.review_engine_preset {
            map.insert("review_engine_preset".to_string(), json!(ep.config_value()));
        }
        map.insert(
            "review_show_estimated_elo".to_string(),
            json!(self.review_show_estimated_elo),
        );
        map.insert(
            "prep_filter_facing_color".to_string(),
            json!(self.prep_filter_facing_color),
        );
        map.insert(
            "category_colors".to_string(),
            json!({
                "otb_classical": rgb_to_hex(self.category_colors.otb_classical),
                "otb_rapid": rgb_to_hex(self.category_colors.otb_rapid),
                "otb_blitz": rgb_to_hex(self.category_colors.otb_blitz),
                "online_classical": rgb_to_hex(self.category_colors.online_classical),
                "online_rapid": rgb_to_hex(self.category_colors.online_rapid),
                "online_blitz": rgb_to_hex(self.category_colors.online_blitz),
                "online_bullet": rgb_to_hex(self.category_colors.online_bullet),
                "correspondence": rgb_to_hex(self.category_colors.correspondence),
                "unknown": rgb_to_hex(self.category_colors.unknown),
            }),
        );
        map.insert(
            "board_theme".to_string(),
            json!(self.board_theme.config_value()),
        );
        map.insert(
            "board_light_rgb".to_string(),
            json!(rgb_to_hex(self.board_light_rgb)),
        );
        map.insert(
            "board_dark_rgb".to_string(),
            json!(rgb_to_hex(self.board_dark_rgb)),
        );
        map.insert(
            "board_show_coords".to_string(),
            json!(self.board_show_coords),
        );
        map.insert(
            "piece_set".to_string(),
            json!(self.piece_set.config_value()),
        );
        if let Some(dir) = self.custom_piece_set_dir.as_deref() {
            map.insert("custom_piece_set_dir".to_string(), json!(dir));
        }
        map.insert("ui_scale_percent".to_string(), json!(self.ui_scale_percent));
        map.insert(
            "font_scale_percent".to_string(),
            json!(self.font_scale_percent),
        );
        serde_json::to_string_pretty(&Value::Object(map)).unwrap_or_default()
    }

    pub fn load() -> Self {
        display_path().map_or_else(Self::default, |path| Self::load_from(&path))
    }

    fn load_from(path: &std::path::Path) -> Self {
        match read_with_backup_json(path) {
            Some(text) => Self::from_json(&text),
            None => Self::default(),
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = display_path().context("no XDG config or HOME directory is available")?;
        write_atomic_with_backup(&path, &self.to_json())
    }
}

/// Optional credentials for the external reference tab.
///
/// Lichess opening-explorer requests are authenticated. A token with no
/// additional scopes is enough. The environment variable
/// `BRETT_LICHESS_TOKEN` takes precedence, which keeps the token out of the
/// config file for users who prefer that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudPrefs {
    pub lichess_token: Option<String>,
    pub explorer_source: crate::cloud::ExplorerSource,
    /// Optional default account for the online-reference card.
    pub lichess_username: Option<String>,
    /// Optional default Chess.com account for the online-reference card.
    /// Public Chess.com game data does not require a password.
    pub chesscom_username: Option<String>,
    /// Fetch a Wikipedia summary when a player profile is opened. This is the
    /// only place Brett requests Wikipedia content; database indexing and
    /// player lists never do.
    pub wikipedia_summaries: bool,
}

impl Default for CloudPrefs {
    fn default() -> Self {
        Self {
            lichess_token: None,
            explorer_source: crate::cloud::ExplorerSource::default(),
            lichess_username: None,
            chesscom_username: None,
            wikipedia_summaries: true,
        }
    }
}

impl CloudPrefs {
    pub fn from_json(text: &str) -> Self {
        let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let lichess_token = value
            .get("lichess_token")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .map(str::to_string);
        let explorer_source = value
            .get("explorer_source")
            .and_then(Value::as_str)
            .map(crate::cloud::ExplorerSource::from_config)
            .unwrap_or_default();
        let username = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string)
        };
        Self {
            lichess_token,
            explorer_source,
            lichess_username: username("lichess_username"),
            chesscom_username: username("chesscom_username"),
            wikipedia_summaries: value
                .get("wikipedia_summaries")
                .and_then(Value::as_bool)
                .unwrap_or(true),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&json!({
            "lichess_token": self.lichess_token,
            "explorer_source": self.explorer_source.config_value(),
            "lichess_username": self.lichess_username,
            "chesscom_username": self.chesscom_username,
            "wikipedia_summaries": self.wikipedia_summaries,
        }))
        .unwrap_or_default()
    }

    pub fn load() -> Self {
        let mut prefs = cloud_path().map_or_else(Self::default, |path| Self::load_from(&path));
        if let Ok(token) = std::env::var("BRETT_LICHESS_TOKEN") {
            let token = token.trim();
            if !token.is_empty() {
                prefs.lichess_token = Some(token.to_string());
            }
        }
        prefs
    }

    pub fn save(&self) -> Result<()> {
        let path = cloud_path().context("no XDG config or HOME directory is available")?;
        write_atomic_with_backup(&path, &self.to_json())
    }

    /// Persist only the explorer choice, leaving the token from the config
    /// file untouched. In particular, an environment token is not copied to
    /// disk just because the corpus was changed.
    pub fn save_explorer_source(source: crate::cloud::ExplorerSource) -> Result<()> {
        let path = cloud_path().context("no XDG config or HOME directory is available")?;
        let mut prefs = read_with_backup_json(&path)
            .map(|text| Self::from_json(&text))
            .unwrap_or_default();
        prefs.explorer_source = source;
        write_atomic_with_backup(&path, &prefs.to_json())
    }

    /// Persist only the Wikipedia-summary choice, leaving credentials and the
    /// explorer choice untouched.
    pub fn save_wikipedia_summaries(enabled: bool) -> Result<()> {
        let path = cloud_path().context("no XDG config or HOME directory is available")?;
        let mut prefs = read_with_backup_json(&path)
            .map(|text| Self::from_json(&text))
            .unwrap_or_default();
        prefs.wikipedia_summaries = enabled;
        write_atomic_with_backup(&path, &prefs.to_json())
    }

    /// Persist only the Lichess token, leaving the explorer and account
    /// choices untouched. Passing `None` removes the token from the file.
    pub fn save_token(token: Option<&str>) -> Result<()> {
        let path = cloud_path().context("no XDG config or HOME directory is available")?;
        let mut prefs = read_with_backup_json(&path)
            .map(|text| Self::from_json(&text))
            .unwrap_or_default();
        prefs.lichess_token = token
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .map(str::to_string);
        write_atomic_with_backup(&path, &prefs.to_json())
    }

    fn load_from(path: &std::path::Path) -> Self {
        match read_with_backup_json(path) {
            Some(text) => Self::from_json(&text),
            None => Self::default(),
        }
    }
}

/// `$XDG_CONFIG_HOME/brett/engine.json`, or `$HOME/.config/...`.
pub fn config_path() -> Option<PathBuf> {
    config_dir().map(|path| path.join("engine.json"))
}

/// `$XDG_CONFIG_HOME/brett/references.json`, or `$HOME/.config/...`.
pub fn cloud_path() -> Option<PathBuf> {
    config_dir().map(|path| path.join("references.json"))
}

/// `$XDG_CONFIG_HOME/brett/preparation.json`, or `$HOME/.config/...`.
pub fn preparation_path() -> Option<PathBuf> {
    config_dir().map(|path| path.join("preparation.json"))
}

/// `$XDG_CONFIG_HOME/brett/display.json`, or `$HOME/.config/...`.
pub fn display_path() -> Option<PathBuf> {
    config_dir().map(|path| path.join("display.json"))
}

/// `$XDG_CONFIG_HOME/brett/leagues.json`, or `$HOME/.config/...`.
pub fn leagues_path() -> Option<PathBuf> {
    config_dir().map(|path| path.join("leagues.json"))
}

/// A user-favorited league entry shown at the top of Leagues & Portals and
/// offered as a quick-pick source in Preparation Setup.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FavoriteLeague {
    pub id: String,
    pub country_code: String,
    pub provider_id: String,
    pub label: String,
    pub target_kind: String,
    pub target_ref: String,
}

impl FavoriteLeague {
    pub fn to_value(&self) -> Value {
        json!({
            "id": self.id,
            "country_code": self.country_code,
            "provider_id": self.provider_id,
            "label": self.label,
            "target_kind": self.target_kind,
            "target_ref": self.target_ref,
        })
    }

    pub fn from_value(value: &Value) -> Option<Self> {
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())?
            .to_string();
        let label = value
            .get("label")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())?
            .to_string();
        Some(Self {
            id,
            country_code: value
                .get("country_code")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_ascii_uppercase(),
            provider_id: value
                .get("provider_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string(),
            label,
            target_kind: value
                .get("target_kind")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string(),
            target_ref: value
                .get("target_ref")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string(),
        })
    }
}

/// Persistent favorites for the Leagues & Portals browser.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeaguePrefs {
    pub favorite_countries: Vec<String>,
    pub favorite_leagues: Vec<FavoriteLeague>,
}

impl LeaguePrefs {
    pub fn load() -> Self {
        let Some(path) = leagues_path() else {
            return Self::default();
        };
        Self::load_from(&path)
    }

    pub fn load_from(path: &std::path::Path) -> Self {
        match read_with_backup_json(path) {
            Some(text) => Self::from_json(&text),
            None => Self::default(),
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = leagues_path().context("no XDG config or HOME directory is available")?;
        write_atomic_with_backup(&path, &self.to_json())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&json!({
            "favorite_countries": self.favorite_countries,
            "favorite_leagues": self.favorite_leagues.iter().map(FavoriteLeague::to_value).collect::<Vec<_>>(),
        }))
        .unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Self {
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            return Self::default();
        };
        let mut favorite_countries: Vec<String> = Vec::new();
        if let Some(arr) = value.get("favorite_countries").and_then(Value::as_array) {
            for item in arr {
                if let Some(code) = item
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_ascii_uppercase)
                    && !favorite_countries.contains(&code)
                {
                    favorite_countries.push(code);
                }
            }
        }
        let mut favorite_leagues: Vec<FavoriteLeague> = Vec::new();
        if let Some(arr) = value.get("favorite_leagues").and_then(Value::as_array) {
            for item in arr {
                if let Some(entry) = FavoriteLeague::from_value(item)
                    && !favorite_leagues.iter().any(|l| l.id == entry.id)
                {
                    favorite_leagues.push(entry);
                }
            }
        }
        Self {
            favorite_countries,
            favorite_leagues,
        }
    }

    #[must_use]
    pub fn is_favorite_country(&self, code: &str) -> bool {
        let upper = code.trim().to_ascii_uppercase();
        !upper.is_empty() && self.favorite_countries.iter().any(|c| c == &upper)
    }

    pub fn toggle_favorite_country(&mut self, code: &str) -> bool {
        let upper = code.trim().to_ascii_uppercase();
        if upper.is_empty() {
            return false;
        }
        if let Some(pos) = self.favorite_countries.iter().position(|c| c == &upper) {
            self.favorite_countries.remove(pos);
            false
        } else {
            self.favorite_countries.push(upper);
            true
        }
    }

    #[must_use]
    pub fn is_favorite_league(&self, id: &str) -> bool {
        !id.is_empty() && self.favorite_leagues.iter().any(|l| l.id == id)
    }

    pub fn toggle_favorite_league(&mut self, league: FavoriteLeague) -> bool {
        if league.id.trim().is_empty() {
            return false;
        }
        if let Some(pos) = self.favorite_leagues.iter().position(|l| l.id == league.id) {
            self.favorite_leagues.remove(pos);
            false
        } else {
            self.favorite_leagues.push(league);
            true
        }
    }
}

/// Return the user's home directory across Linux, macOS, and Windows.
#[must_use]
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Some(p) = std::env::var_os("USERPROFILE")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
        {
            return Some(p);
        }
        let drive = std::env::var_os("HOMEDRIVE").filter(|v| !v.is_empty())?;
        let path = std::env::var_os("HOMEPATH").filter(|v| !v.is_empty())?;
        let mut combined = PathBuf::from(drive);
        combined.push(path);
        return Some(combined);
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
}

/// Platform-appropriate configuration directory for Brett.
///
/// Honors `XDG_CONFIG_HOME` when set. On macOS, preserves an existing
/// `~/.config/brett` directory for seamless migration before falling back to
/// `~/Library/Application Support/Brett`. On Windows, uses `%APPDATA%\Brett`.
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    #[cfg(test)]
    {
        Some(std::env::temp_dir().join(format!("brett-test-config-{}", std::process::id())))
    }
    #[cfg(not(test))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
        {
            return Some(xdg.join("brett"));
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(appdata) = std::env::var_os("APPDATA")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
            {
                return Some(appdata.join("Brett"));
            }
            return home_dir().map(|h| h.join("AppData").join("Roaming").join("Brett"));
        }
        #[cfg(target_os = "macos")]
        {
            let home = home_dir()?;
            let legacy = home.join(".config").join("brett");
            if legacy.exists() {
                return Some(legacy);
            }
            return Some(home.join("Library").join("Application Support").join("Brett"));
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let home = home_dir()?;
            Some(home.join(".config").join("brett"))
        }
    }
}

/// Platform-appropriate cache directory for Brett.
///
/// Honors `XDG_CACHE_HOME` when set. On macOS, preserves an existing
/// `~/.cache/brett` directory before falling back to `~/Library/Caches/Brett`.
/// On Windows, uses `%LOCALAPPDATA%\Brett\cache`.
#[must_use]
pub fn cache_dir() -> Option<PathBuf> {
    #[cfg(test)]
    {
        Some(std::env::temp_dir().join(format!("brett-test-cache-{}", std::process::id())))
    }
    #[cfg(not(test))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
        {
            return Some(xdg.join("brett"));
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(local) = std::env::var_os("LOCALAPPDATA")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
            {
                return Some(local.join("Brett").join("cache"));
            }
            return home_dir().map(|h| {
                h.join("AppData")
                    .join("Local")
                    .join("Brett")
                    .join("cache")
            });
        }
        #[cfg(target_os = "macos")]
        {
            let home = home_dir()?;
            let legacy = home.join(".cache").join("brett");
            if legacy.exists() {
                return Some(legacy);
            }
            return Some(home.join("Library").join("Caches").join("Brett"));
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let home = home_dir()?;
            Some(home.join(".cache").join("brett"))
        }
    }
}

/// Platform-appropriate persistent data directory for Brett.
#[must_use]
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(test)]
    {
        Some(std::env::temp_dir().join(format!("brett-test-data-{}", std::process::id())))
    }
    #[cfg(not(test))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
        {
            return Some(xdg.join("brett"));
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(local) = std::env::var_os("LOCALAPPDATA")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
            {
                return Some(local.join("Brett").join("data"));
            }
            return home_dir().map(|h| h.join("AppData").join("Local").join("Brett").join("data"));
        }
        #[cfg(target_os = "macos")]
        {
            let home = home_dir()?;
            return Some(home.join("Library").join("Application Support").join("Brett"));
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let home = home_dir()?;
            Some(home.join(".local").join("share").join("brett"))
        }
    }
}

/// Unified bundle containing all configuration files for seamless migration
/// across machines and operating systems.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsBundle {
    pub engine: EnginePrefs,
    pub references: CloudPrefs,
    pub preparation: PreparationPrefs,
    pub display: DisplayPrefs,
    pub leagues: LeaguePrefs,
}

impl SettingsBundle {
    pub fn current() -> Self {
        Self {
            engine: EnginePrefs::load(),
            references: CloudPrefs::load(),
            preparation: PreparationPrefs::load(),
            display: DisplayPrefs::load(),
            leagues: LeaguePrefs::load(),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&json!({
            "version": 1,
            "engine": serde_json::from_str::<Value>(&self.engine.to_json()).unwrap_or(Value::Null),
            "references": serde_json::from_str::<Value>(&self.references.to_json()).unwrap_or(Value::Null),
            "preparation": serde_json::from_str::<Value>(&self.preparation.to_json()).unwrap_or(Value::Null),
            "display": serde_json::from_str::<Value>(&self.display.to_json()).unwrap_or(Value::Null),
            "leagues": serde_json::from_str::<Value>(&self.leagues.to_json()).unwrap_or(Value::Null),
        }))
        .unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<Self> {
        let value: Value = serde_json::from_str(text).context("parsing settings bundle JSON")?;
        let engine_str = value
            .get("engine")
            .map(|v| v.to_string())
            .unwrap_or_default();
        let ref_str = value
            .get("references")
            .map(|v| v.to_string())
            .unwrap_or_default();
        let prep_str = value
            .get("preparation")
            .map(|v| v.to_string())
            .unwrap_or_default();
        let disp_str = value
            .get("display")
            .map(|v| v.to_string())
            .unwrap_or_default();
        let league_str = value
            .get("leagues")
            .map(|v| v.to_string())
            .unwrap_or_default();

        Ok(Self {
            engine: EnginePrefs::from_json(&engine_str),
            references: CloudPrefs::from_json(&ref_str),
            preparation: PreparationPrefs::from_json(&prep_str),
            display: DisplayPrefs::from_json(&disp_str),
            leagues: LeaguePrefs::from_json(&league_str),
        })
    }

    pub fn save_all(&self) -> Result<()> {
        self.engine.save()?;
        self.references.save()?;
        self.preparation.save()?;
        self.display.save()?;
        self.leagues.save()?;
        Ok(())
    }

    pub fn export_to_file(&self, target_path: &std::path::Path) -> Result<()> {
        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent)?;
        }
        write_atomic_with_backup(target_path, &self.to_json())
    }

    pub fn import_from_file(source_path: &std::path::Path) -> Result<Self> {
        let text = fs::read_to_string(source_path)?;
        let bundle = Self::from_json(&text)?;
        bundle.save_all()?;
        Ok(bundle)
    }
}

/// Detect whether the host has an integrated or external touchscreen digitizer.
///
/// On Linux this parses `/proc/bus/input/devices` for `INPUT_PROP_DIRECT` plus
/// multitouch position axes (ignoring touchpads and pens). On Windows it queries
/// `GetSystemMetrics(SM_DIGITIZER)`.
#[must_use]
pub fn detect_hardware_touchscreen() -> bool {
    #[cfg(target_os = "linux")]
    {
        fs::read_to_string("/proc/bus/input/devices")
            .ok()
            .is_some_and(|text| parse_proc_bus_input_has_touchscreen(&text))
    }
    #[cfg(target_os = "windows")]
    {
        const SM_DIGITIZER: i32 = 94;
        const NID_INTEGRATED_TOUCH: i32 = 0x01;
        const NID_EXTERNAL_TOUCH: i32 = 0x02;
        const NID_READY: i32 = 0x80;
        unsafe extern "system" {
            fn GetSystemMetrics(n_index: i32) -> i32;
        }
        // SAFETY: `GetSystemMetrics` is a pure read-only Win32 query with no pointer arguments.
        let flags = unsafe { GetSystemMetrics(SM_DIGITIZER) };
        (flags & (NID_INTEGRATED_TOUCH | NID_EXTERNAL_TOUCH)) != 0 && (flags & NID_READY) != 0
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        false
    }
}

fn bitmap_has_bit(hex_words: &str, bit: u32) -> bool {
    let words: Vec<&str> = hex_words.split_whitespace().collect();
    if words.is_empty() {
        return false;
    }
    let word_bits = 64u32;
    let word_idx_from_end = (bit / word_bits) as usize;
    let bit_in_word = bit % word_bits;
    if word_idx_from_end >= words.len() {
        return false;
    }
    let word_str = words[words.len() - 1 - word_idx_from_end];
    u64::from_str_radix(word_str, 16)
        .ok()
        .is_some_and(|v| (v & (1u64 << bit_in_word)) != 0)
}

/// Pure parser for Linux `/proc/bus/input/devices` checking for a direct
/// touchscreen device (`INPUT_PROP_DIRECT` + `ABS_MT_POSITION_X/Y`, or direct
/// `ABS_X/Y` non-pen touch device).
#[must_use]
pub fn parse_proc_bus_input_has_touchscreen(text: &str) -> bool {
    let mut name = String::new();
    let mut prop = String::new();
    let mut abs = String::new();
    let check = |name: &str, prop: &str, abs: &str| -> bool {
        if prop.is_empty() || abs.is_empty() {
            return false;
        }
        // INPUT_PROP_DIRECT = bit 1 (0x2); excludes indirect touchpads (PROP=5 = POINTER | BUTTONPAD).
        let is_direct = bitmap_has_bit(prop, 1);
        if !is_direct {
            return false;
        }
        let lower_name = name.to_ascii_lowercase();
        if lower_name.contains("pen")
            || lower_name.contains("stylus")
            || lower_name.contains("eraser")
        {
            return false;
        }
        // ABS_MT_POSITION_X = 53, ABS_MT_POSITION_Y = 54
        let has_mt_pos = bitmap_has_bit(abs, 53) && bitmap_has_bit(abs, 54);
        let has_xy = bitmap_has_bit(abs, 0) && bitmap_has_bit(abs, 1);
        has_mt_pos || (has_xy && lower_name.contains("touch"))
    };

    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() {
            if check(&name, &prop, &abs) {
                return true;
            }
            name.clear();
            prop.clear();
            abs.clear();
        } else if let Some(rest) = t.strip_prefix("N: Name=") {
            name = rest.trim_matches('"').to_string();
        } else if let Some(rest) = t.strip_prefix("B: PROP=") {
            prop = rest.to_string();
        } else if let Some(rest) = t.strip_prefix("B: ABS=") {
            abs = rest.to_string();
        }
    }
    check(&name, &prop, &abs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn engine_prefs_round_trip() {
        let prefs = EnginePrefs::new(
            Some(PathBuf::from("/opt/engines/stockfish")),
            6,
            1024,
            true,
            true,
        );
        assert_eq!(EnginePrefs::from_json(&prefs.to_json()), prefs);
    }

    #[test]
    fn engine_cache_prefs() {
        let default_prefs = EnginePrefs::default();
        assert!(default_prefs.cache_engine_analysis);
        assert!(default_prefs.heuristic_supersede);

        let custom = EnginePrefs::new(None, 4, 256, false, false);
        let json = custom.to_json();
        let loaded = EnginePrefs::from_json(&json);
        assert_eq!(loaded, custom);
        assert!(!loaded.cache_engine_analysis);
        assert!(!loaded.heuristic_supersede);
    }

    #[test]
    fn engine_slots_round_trip() {
        let prefs = EnginePrefs {
            engines: vec![
                EngineSlotConfig {
                    path: Some(PathBuf::from("/usr/bin/stockfish")),
                    label: Some("SF 17".to_string()),
                    threads: 4,
                    hash_mb: 256,
                    enabled: true,
                },
                EngineSlotConfig {
                    path: Some(PathBuf::from("/usr/bin/lc0")),
                    label: None,
                    threads: 2,
                    hash_mb: 128,
                    enabled: true,
                },
                EngineSlotConfig {
                    path: Some(PathBuf::from("/usr/bin/komodo")),
                    label: None,
                    threads: 2,
                    hash_mb: 64,
                    enabled: false,
                },
                EngineSlotConfig {
                    path: Some(PathBuf::from("/usr/bin/berserk")),
                    label: Some("Berserk 13".to_string()),
                    threads: 6,
                    hash_mb: 1024,
                    enabled: true,
                },
            ],
            ..EnginePrefs::default()
        };
        let json = prefs.to_json();
        let loaded = EnginePrefs::from_json(&json);
        assert_eq!(loaded, prefs);
        assert_eq!(loaded.engines.len(), 4);
        assert_eq!(loaded.engines[3].label.as_deref(), Some("Berserk 13"));
        assert!(!loaded.engines[2].enabled);
    }

    #[test]
    fn system_hardware_presets_use_power_of_two_hash_and_tailored_threads() {
        let hw = SystemHardware {
            logical_cpus: 12,
            physical_cores: 10,
            total_ram_mb: 31_729,
            gpu_kind: GpuKind::Intel,
        };
        assert_eq!(EnginePreset::Light.compute(hw), (3, 1024));
        assert_eq!(EnginePreset::Balanced.compute(hw), (6, 4096));
        assert_eq!(EnginePreset::Performance.compute(hw), (10, 16384));
        assert_eq!(floor_power_of_two_mb(27_728), 16_384);
        assert!(hw.max_hash_mb() >= 27_728 && hw.max_hash_mb() < hw.total_ram_mb);
        assert_eq!(
            SystemHardware::parse_meminfo_mb("MemTotal:       32490840 kB\n"),
            Some(31_729)
        );
    }

    #[test]
    fn cpuinfo_parser_and_heterogeneous_multi_engine_presets() {
        let cpuinfo = "\
processor\t: 0\nphysical id\t: 0\ncore id\t\t: 0\n\n\
processor\t: 1\nphysical id\t: 0\ncore id\t\t: 0\n\n\
processor\t: 2\nphysical id\t: 0\ncore id\t\t: 4\n\n\
processor\t: 3\nphysical id\t: 0\ncore id\t\t: 4\n\n\
processor\t: 4\nphysical id\t: 0\ncore id\t\t: 8\n";
        assert_eq!(
            SystemHardware::parse_cpuinfo_physical_cores(cpuinfo),
            Some(3)
        );

        assert_eq!(
            EngineComputeProfile::detect("/usr/bin/lc0", None),
            EngineComputeProfile::GpuNeural
        );
        assert_eq!(
            EngineComputeProfile::detect("/usr/bin/stockfish", None),
            EngineComputeProfile::CpuAlphaBeta
        );

        let hw = SystemHardware {
            logical_cpus: 12,
            physical_cores: 10,
            total_ram_mb: 31_729,
            gpu_kind: GpuKind::Nvidia,
        };
        // Lc0 + Stockfish active together under Performance:
        // Lc0 keeps 2 CPU feeder threads + 1024 MB NNCache, giving Stockfish 8T + 8192 MB!
        let alloc = EnginePreset::Performance.allocate_for_slots(
            hw,
            &[
                (0, EngineComputeProfile::CpuAlphaBeta),
                (1, EngineComputeProfile::GpuNeural),
            ],
        );
        assert_eq!(alloc, vec![(0, 8, 8192), (1, 2, 1024)]);

        // Two CPU engines active simultaneously split budget evenly without oversubscription:
        let dual_cpu = EnginePreset::Performance.allocate_for_slots(
            hw,
            &[
                (0, EngineComputeProfile::CpuAlphaBeta),
                (1, EngineComputeProfile::CpuAlphaBeta),
            ],
        );
        assert_eq!(dual_cpu, vec![(0, 5, 8192), (1, 5, 8192)]);
    }

    #[test]
    fn engine_prefs_clamp_and_default_on_bad_input() {
        let parsed = EnginePrefs::from_json(
            r#"{"engine_path":" /tmp/engine ","threads":0,"hash_mb":999999}"#,
        );
        assert_eq!(parsed.path, Some(PathBuf::from("/tmp/engine")));
        assert_eq!(parsed.threads, 1);
        assert_eq!(parsed.hash_mb, 32_768);
        assert_eq!(EnginePrefs::from_json("not json"), EnginePrefs::default());
    }

    #[test]
    fn preparation_prefs_round_trip_and_clamp() {
        let prefs = PreparationPrefs {
            reference_path: Some(PathBuf::from("/data/masters.pgn")),
            correspondence_path: Some(PathBuf::from("/data/correspondence.si4")),
            correspondence_enabled: false,
            reference_enabled: false,
            rating_band: 250,
            rating_offset: 75,
            prep_player_names: vec!["Carlsen, Magnus".to_string()],
            exclude_chesscom: false,
            correspondence_download_dismissed: false,
            reference_setup_dismissed: true,
            prep_include_online: true,
            prep_mode: PrepMode::Smart,
            prep_cache_enabled: false,
            prep_cache_ttl_hours: 24,
            prep_cache_reverse_color: true,
            prep_reverse_cache_ttl_hours: 96,
            prep_online_accounts: std::collections::HashMap::new(),
        };
        assert_eq!(PreparationPrefs::from_json(&prefs.to_json()), prefs);
        assert!(PreparationPrefs::default().prep_cache_enabled);
        assert_eq!(PreparationPrefs::default().prep_cache_ttl_hours, 72);
        assert!(!PreparationPrefs::default().prep_cache_reverse_color);
        assert_eq!(PreparationPrefs::default().prep_reverse_cache_ttl_hours, 72);

        let parsed = PreparationPrefs::from_json(
            r#"{"reference_path":" /tmp/ref.pgn ","reference_enabled":true,"rating_band":9999,"rating_offset":-9999,"prep_cache_ttl_hours":999,"prep_reverse_cache_ttl_hours":0}"#,
        );
        assert_eq!(parsed.reference_path, Some(PathBuf::from("/tmp/ref.pgn")));
        assert_eq!(parsed.rating_band, 1_000);
        assert_eq!(parsed.rating_offset, -1_000);
        assert_eq!(parsed.prep_cache_ttl_hours, 168);
        assert_eq!(parsed.prep_reverse_cache_ttl_hours, 1);
    }

    #[test]
    fn cloud_prefs_round_trip_and_trim() {
        let prefs = CloudPrefs {
            lichess_token: Some("lip_abc123".to_string()),
            explorer_source: crate::cloud::ExplorerSource::Lichess,
            lichess_username: Some("DrNykterstein".to_string()),
            chesscom_username: Some("MagnusCarlsen".to_string()),
            wikipedia_summaries: false,
        };
        assert_eq!(CloudPrefs::from_json(&prefs.to_json()), prefs);
        assert!(CloudPrefs::default().wikipedia_summaries);
        assert!(!CloudPrefs::from_json(r#"{"wikipedia_summaries":false}"#).wikipedia_summaries);
        assert!(CloudPrefs::from_json("{}").wikipedia_summaries);

        let parsed = CloudPrefs::from_json(r#"{"lichess_token":"  lip_trim  "}"#);
        assert_eq!(parsed.lichess_token.as_deref(), Some("lip_trim"));
        assert_eq!(
            parsed.explorer_source,
            crate::cloud::ExplorerSource::Masters
        );
        assert_eq!(
            CloudPrefs::from_json(r#"{"explorer_source":"lichess"}"#).explorer_source,
            crate::cloud::ExplorerSource::Lichess
        );
        assert_eq!(
            CloudPrefs::from_json(r#"{"lichess_token":"   "}"#).lichess_token,
            None
        );
        assert_eq!(
            CloudPrefs::from_json(r#"{"chesscom_username":"  Hikaru  "}"#)
                .chesscom_username
                .as_deref(),
            Some("Hikaru")
        );
    }

    #[test]
    fn display_prefs_round_trip_and_default() {
        let prefs = DisplayPrefs {
            rating_priority: RatingPriority::Dwz,
            show_all_ratings: true,
            engine_view: "cloud".to_string(),
            engine_auto: false,
            opening_tree_path: "/tmp/masters.pgn".to_string(),
            opening_book_path: "/tmp/perfect.abk".to_string(),
            last_database_dir: Some(PathBuf::from("/tmp/databases")),
            last_print_dir: Some(PathBuf::from("/tmp/prints")),
            default_database_format: "si4".to_string(),
            prep_recent_games_height: 340,
            multi_view: true,
            visible_tab_names: vec!["Moves".to_string(), "Engine".to_string()],
            open_shelf_paths: vec![PathBuf::from("/tmp/my.2cbh")],
            last_twic_issue: Some(1671),
            recent_files: vec![PathBuf::from("/tmp/game.pgn")],
            prep_recent_limit: 25,
            show_empty_pgn_tags: true,
            hover_moves: true,
            hover_preview_delay_ms: 750,
            show_player_photos: false,
            photo_size: PhotoSize::Medium,
            champion_lineage: ChampionLineage::Classical,
            show_nav_buttons: true,
            touch_mode: TouchMode::On,
            confirm_leave_edited_game: true,
            show_material_counter: false,
            show_news_on_launch: true,
            show_pgn_tags: false,
            header_card_expanded: false,
            pgn_tags_card_expanded: false,
            review_panel_expanded: true,
            show_annotations: false,
            show_clocks: false,
            engine_bar: false,
            show_engine_arrows: false,
            engine_arrow_count: 3,
            review_skip_book: false,
            review_notify_os: false,
            review_book_min_games: 5,
            review_book_max_plies: 24,
            trend_window: crate::recent::TrendWindow::SixMonths,
            trend_baseline: crate::recent::TrendBaseline::Prior24Months,
            trend_min_games: 15,
            trend_source: crate::recent::TrendSource::LichessMasters,
            engine_limit_mode: "depth".to_string(),
            engine_depth: 30,
            engine_time_ms: 2_500,
            prep_filter_facing_color: true,
            category_colors: GameCategoryColors::default(),
            board_theme: BoardTheme::TournamentGreen,
            board_light_rgb: BoardTheme::TournamentGreen.default_colors().0,
            board_dark_rgb: BoardTheme::TournamentGreen.default_colors().1,
            board_show_coords: false,
            piece_set: PieceSetChoice::CburnettBlueSteel,
            custom_piece_set_dir: Some("/tmp/pieces".to_string()),
            ui_scale_percent: 115,
            font_scale_percent: 120,
            review_preset: ReviewPreset::Thorough,
            review_engine_preset: Some(EnginePreset::Performance),
            review_show_estimated_elo: true,
        };
        assert_eq!(DisplayPrefs::from_json(&prefs.to_json()), prefs);
        assert_eq!(DisplayPrefs::from_json("not json"), DisplayPrefs::default());
        assert!(!DisplayPrefs::default().review_show_estimated_elo);
        assert!(
            DisplayPrefs::from_json(r#"{"review_show_estimated_elo":true}"#)
                .review_show_estimated_elo
        );
        assert_eq!(
            DisplayPrefs::default().trend_source,
            crate::recent::TrendSource::ActiveTree
        );
        assert_eq!(
            DisplayPrefs::from_json(r#"{"trend_source":"chessabc"}"#).trend_source,
            crate::recent::TrendSource::ChessAbc
        );
        assert_eq!(
            DisplayPrefs::from_json(r#"{"trend_source":"lichess_masters"}"#).trend_source,
            crate::recent::TrendSource::LichessMasters
        );
        assert_eq!(
            DisplayPrefs::from_json(r#"{"rating_priority":"uscf"}"#).rating_priority,
            RatingPriority::Uscf
        );
        assert!(!DisplayPrefs::default().show_empty_pgn_tags);
        assert!(!DisplayPrefs::default().hover_moves);
        assert_eq!(DisplayPrefs::default().hover_preview_delay_ms, 500);
        assert_eq!(
            DisplayPrefs::from_json(r#"{"hover_preview_delay_ms":99999}"#).hover_preview_delay_ms,
            2_000
        );
        assert_eq!(
            DisplayPrefs::from_json(r#"{"hover_preview_delay_ms":0}"#).hover_preview_delay_ms,
            0
        );
        assert!(DisplayPrefs::default().show_player_photos);
        assert!(!DisplayPrefs::default().show_nav_buttons);
        assert_eq!(DisplayPrefs::default().touch_mode, TouchMode::Auto);
        assert!(!DisplayPrefs::default().confirm_leave_edited_game);
        assert!(DisplayPrefs::default().show_material_counter);
        assert!(!DisplayPrefs::default().show_news_on_launch);
        assert_eq!(
            DisplayPrefs::from_json(r#"{"touch_mode":"on"}"#).touch_mode,
            TouchMode::On
        );
        assert_eq!(
            DisplayPrefs::from_json(r#"{"touch_mode":"off"}"#).touch_mode,
            TouchMode::Off
        );
        assert!(DisplayPrefs::default().show_pgn_tags);
        assert!(!DisplayPrefs::default().show_annotations);
        assert!(DisplayPrefs::default().engine_bar);
        assert!(DisplayPrefs::default().show_engine_arrows);
        assert_eq!(DisplayPrefs::default().engine_arrow_count, 2);
        assert!(DisplayPrefs::default().review_skip_book);
        assert!(DisplayPrefs::default().review_notify_os);
        assert_eq!(DisplayPrefs::default().review_book_min_games, 3);
        assert_eq!(DisplayPrefs::default().review_book_max_plies, 30);
        assert_eq!(
            DisplayPrefs::from_json(r#"{"review_book_min_games":0,"review_book_max_plies":999}"#)
                .review_book_min_games,
            1
        );
        assert_eq!(
            DisplayPrefs::from_json(r#"{"review_book_min_games":0,"review_book_max_plies":999}"#)
                .review_book_max_plies,
            80
        );
        assert!(!DisplayPrefs::default().show_all_ratings);
        assert!(DisplayPrefs::default().engine_auto);
        assert!(!DisplayPrefs::from_json(r#"{"engine_auto":false}"#).engine_auto);
        assert_eq!(DisplayPrefs::default().engine_view, "both");
        assert_eq!(
            DisplayPrefs::from_json(r#"{"engine_view":"CLOUD"}"#).engine_view,
            "cloud"
        );
        assert_eq!(
            DisplayPrefs::from_json(r#"{"engine_view":"nonsense"}"#).engine_view,
            "both"
        );
    }

    #[test]
    fn display_prefs_remember_the_last_database_directory() {
        let parsed = DisplayPrefs::from_json(r#"{"last_database_dir":"/home/tester/Chess"}"#);
        assert_eq!(
            parsed.last_database_dir.as_deref(),
            Some(std::path::Path::new("/home/tester/Chess"))
        );
        assert!(parsed.to_json().contains("last_database_dir"));
        assert_eq!(
            DisplayPrefs::from_json(r#"{"last_database_dir":"  "}"#).last_database_dir,
            None
        );
        assert_eq!(DisplayPrefs::default().last_database_dir, None);
    }

    #[test]
    fn display_prefs_remember_the_last_print_directory() {
        let parsed = DisplayPrefs::from_json(r#"{"last_print_dir":"/home/tester/Documents"}"#);
        assert_eq!(
            parsed.last_print_dir.as_deref(),
            Some(std::path::Path::new("/home/tester/Documents"))
        );
        assert!(parsed.to_json().contains("last_print_dir"));
        assert_eq!(
            DisplayPrefs::from_json(r#"{"last_print_dir":"  "}"#).last_print_dir,
            None
        );
        assert_eq!(DisplayPrefs::default().last_print_dir, None);
    }

    #[test]
    fn display_prefs_show_clocks_defaults_on_and_round_trips() {
        assert!(DisplayPrefs::default().show_clocks);
        let prefs = DisplayPrefs {
            show_clocks: false,
            ..DisplayPrefs::default()
        };
        assert_eq!(DisplayPrefs::from_json(&prefs.to_json()), prefs);
        assert!(!DisplayPrefs::from_json(r#"{"show_clocks":false}"#).show_clocks);
        assert!(DisplayPrefs::from_json(r#"{"show_clocks":"false"}"#).show_clocks);
    }

    #[test]
    fn display_prefs_photo_size_and_champion_lineage() {
        let prefs = DisplayPrefs {
            photo_size: PhotoSize::Large,
            champion_lineage: ChampionLineage::Classical,
            ..DisplayPrefs::default()
        };
        assert_eq!(DisplayPrefs::from_json(&prefs.to_json()), prefs);

        assert_eq!(DisplayPrefs::default().photo_size, PhotoSize::Small);
        assert_eq!(
            DisplayPrefs::default().champion_lineage,
            ChampionLineage::Fide
        );
        assert_eq!(PhotoSize::Small.pixels(), 38.0);
        assert_eq!(PhotoSize::Medium.pixels(), 54.0);
        assert_eq!(PhotoSize::Large.pixels(), 72.0);
        assert_eq!(PhotoSize::from_config("MEDIUM"), PhotoSize::Medium);
        assert_eq!(PhotoSize::from_config("nonsense"), PhotoSize::Small);
        assert_eq!(
            ChampionLineage::from_config("classical"),
            ChampionLineage::Classical
        );
        assert_eq!(
            ChampionLineage::from_config("nonsense"),
            ChampionLineage::Fide
        );
        assert_eq!(
            DisplayPrefs::from_json(r#"{"photo_size":"large"}"#).photo_size,
            PhotoSize::Large
        );
        assert_eq!(
            DisplayPrefs::from_json(r#"{"champion_lineage":"classical"}"#).champion_lineage,
            ChampionLineage::Classical
        );
    }

    #[test]
    fn preparation_and_display_prefs_clamp_new_fields() {
        let parsed = PreparationPrefs::from_json(
            r#"{"correspondence_enabled":false,"prep_player_names":[" Carlsen, Magnus ","","Nakamura, Hikaru"]}"#,
        );
        assert!(!parsed.correspondence_enabled);
        assert!(!parsed.reference_setup_dismissed);
        assert!(
            PreparationPrefs::from_json(r#"{"reference_setup_dismissed":true}"#)
                .reference_setup_dismissed
        );
        assert_eq!(
            parsed.prep_player_names,
            vec![
                "Carlsen, Magnus".to_string(),
                "Nakamura, Hikaru".to_string()
            ]
        );
        let display = DisplayPrefs::from_json(
            r#"{"opening_book_path":" /tmp/book.ctg ","prep_recent_limit":999}"#,
        );
        assert_eq!(display.opening_book_path, "/tmp/book.ctg");
        assert_eq!(display.prep_recent_limit, 100);
        assert_eq!(
            DisplayPrefs::from_json(r#"{"prep_recent_limit":0}"#).prep_recent_limit,
            1
        );
    }

    #[test]
    fn engine_prefs_save_and_load_file() {
        let dir = std::env::temp_dir().join(format!(
            "brett-settings-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("brett/engine.json");
        let prefs = EnginePrefs::new(
            Some(PathBuf::from("/opt/engines/stockfish")),
            4,
            256,
            true,
            true,
        );
        assert_eq!(EnginePrefs::load_from(&path), EnginePrefs::default());
        prefs.save_to(&path).unwrap();
        assert_eq!(EnginePrefs::load_from(&path), prefs);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn settings_bundle_round_trip() {
        let bundle = SettingsBundle {
            engine: EnginePrefs::new(
                Some(PathBuf::from("/usr/bin/stockfish")),
                8,
                512,
                true,
                false,
            ),
            references: CloudPrefs {
                lichess_token: Some("token123".to_string()),
                lichess_username: Some("grandmaster".to_string()),
                chesscom_username: None,
                explorer_source: crate::cloud::ExplorerSource::Lichess,
                wikipedia_summaries: true,
            },
            preparation: PreparationPrefs::default(),
            display: DisplayPrefs::default(),
            leagues: LeaguePrefs::default(),
        };

        let json = bundle.to_json();
        let loaded = SettingsBundle::from_json(&json).unwrap();
        assert_eq!(loaded.engine, bundle.engine);
        assert_eq!(
            loaded.references.lichess_token,
            Some("token123".to_string())
        );
        assert_eq!(
            loaded.references.lichess_username,
            Some("grandmaster".to_string())
        );
    }

    #[test]
    fn display_prefs_round_trips_game_category_colors() {
        let mut prefs = DisplayPrefs::default();
        prefs.category_colors.otb_classical = [0x11, 0x22, 0x33];
        prefs.category_colors.online_bullet = [0xAA, 0xBB, 0xCC];
        let json = prefs.to_json();
        assert!(json.contains("#112233"));
        assert!(json.contains("#AABBCC"));
        let loaded = DisplayPrefs::from_json(&json);
        assert_eq!(loaded.category_colors.otb_classical, [0x11, 0x22, 0x33]);
        assert_eq!(loaded.category_colors.online_bullet, [0xAA, 0xBB, 0xCC]);
        assert_eq!(
            loaded.category_colors.otb_rapid,
            GameCategoryColors::default().otb_rapid
        );
    }

    #[test]
    fn game_category_colors_color_for_and_set_color_for_all_variants() {
        let mut colors = GameCategoryColors::default();
        for (i, &cat) in crate::players::GameCategory::ALL.iter().enumerate() {
            let rgb = [(i * 10) as u8, (i * 20) as u8, (i * 25) as u8];
            colors.set_color_for(cat, rgb);
            assert_eq!(colors.color_for(cat), rgb);
        }
    }

    #[test]
    fn atomic_write_recovers_from_corrupt_primary_using_bak() {
        let dir = std::env::temp_dir().join(format!(
            "brett-settings-atomic-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("display.json");
        let first = DisplayPrefs {
            default_database_format: "si4".to_string(),
            last_twic_issue: Some(1660),
            ..DisplayPrefs::default()
        };
        write_atomic_with_backup(&path, &first.to_json()).unwrap();
        let second = DisplayPrefs {
            default_database_format: "2cbh".to_string(),
            last_twic_issue: Some(1671),
            ..DisplayPrefs::default()
        };
        write_atomic_with_backup(&path, &second.to_json()).unwrap();
        // Corrupt primary file; read_with_backup_json must recover first's valid JSON.
        fs::write(&path, "{corrupt json").unwrap();
        let recovered = DisplayPrefs::load_from(&path);
        assert_eq!(recovered.last_twic_issue, Some(1660));
        assert_eq!(recovered.default_database_format, "si4");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn league_prefs_round_trip_and_bundle_backward_compatibility() {
        let mut prefs = LeaguePrefs::default();
        assert!(prefs.toggle_favorite_country("aut"));
        assert!(prefs.is_favorite_country("AUT"));
        assert!(prefs.toggle_favorite_league(FavoriteLeague {
            id: "cr:1404438".to_string(),
            country_code: "AUT".to_string(),
            provider_id: "chess-results-aut".to_string(),
            label: "1. Bundesliga".to_string(),
            target_kind: "chess_results".to_string(),
            target_ref: "brett-cr-post:https://s1.chess-results.com/PartieSuche.aspx?lan=1&art=4&tnr=1404438".to_string(),
        }));
        assert!(prefs.is_favorite_league("cr:1404438"));

        let parsed = LeaguePrefs::from_json(&prefs.to_json());
        assert_eq!(parsed, prefs);

        let bundle = SettingsBundle {
            engine: EnginePrefs::default(),
            references: CloudPrefs::default(),
            preparation: PreparationPrefs::default(),
            display: DisplayPrefs::default(),
            leagues: prefs.clone(),
        };
        let bundle_parsed = SettingsBundle::from_json(&bundle.to_json()).unwrap();
        assert_eq!(bundle_parsed.leagues, prefs);

        // Old settings bundle JSON without `leagues` defaults cleanly.
        let legacy =
            SettingsBundle::from_json(r#"{"version":1,"display":{"show_clocks":false}}"#).unwrap();
        assert_eq!(legacy.leagues, LeaguePrefs::default());
        assert!(!legacy.display.show_clocks);
    }

    #[test]
    fn detects_hardware_touchscreen_from_proc_bus_input_devices() {
        let sample = r#"
I: Bus=0018 Vendor=04f3 Product=31ec Version=0100
N: Name="ELAN07AF:00 04F3:31EC Touchpad"
B: PROP=5
B: ABS=2e0800000000003

I: Bus=0003 Vendor=046d Product=4074 Version=0111
N: Name="Logitech G305"
B: PROP=0
B: ABS=100000000

I: Bus=0018 Vendor=056a Product=4a28 Version=0100
N: Name="Wacom HID 4A28 Pen"
B: PROP=2
B: ABS=1000d000003
"#;
        assert!(!parse_proc_bus_input_has_touchscreen(sample));

        let with_touch = format!(
            "{sample}\nI: Bus=0018 Vendor=056a Product=4a28 Version=0100\nN: Name=\"Wacom HID 4A28 Finger\"\nB: PROP=2\nB: ABS=260800000000003\n"
        );
        assert!(parse_proc_bus_input_has_touchscreen(&with_touch));
    }
}
