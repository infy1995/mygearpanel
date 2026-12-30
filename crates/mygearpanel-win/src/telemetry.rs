//! Lightweight native Windows hardware telemetry for live OLED displays.
//!
//! Reads only the metrics requested in [`TelemetryRequest`], without any new
//! dependency or background service:
//! - CPU load (%) via `GetSystemTimes`
//! - CPU temperature (°C) via Windows PDH `Thermal Zone Information` counters
//!   when ACPI exposes a thermal zone named after the CPU (driverless, user-mode)
//! - RAM usage (%) via `GlobalMemoryStatusEx`
//! - Local clock (`HH:MM:SS`) via `GetLocalTime`
//! - NVIDIA GPU load (%) and temperature (°C) via dynamically loaded `nvml.dll`

use std::ffi::c_void;
use std::mem::{size_of, transmute_copy};

use windows::Win32::Foundation::{
    ERROR_MOD_NOT_FOUND, ERROR_SUCCESS, FILETIME, FreeLibrary, HMODULE,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE,
    PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::Win32::System::SystemInformation::{
    GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::{PCSTR, PCWSTR, s, w};

use crate::window::size_of_u32;

/// NVML temperature sensor index for the GPU die (`NVML_TEMPERATURE_GPU`).
const NVML_TEMPERATURE_GPU: u32 = 0;

/// NVML success return code (`NVML_SUCCESS`).
const NVML_SUCCESS: u32 = 0;

/// Plausible range for a reported CPU / ACPI thermal zone temperature (°C).
const MIN_VALID_CPU_TEMP_C: i16 = 1;
const MAX_VALID_CPU_TEMP_C: i16 = 130;

/// Which native metrics [`SystemTelemetry::sample`] should read.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag independently enables one telemetry metric"
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TelemetryRequest {
    /// Read overall CPU load (%).
    pub cpu_load: bool,
    /// Read CPU / ACPI thermal zone temperature (°C), if available.
    pub cpu_temp: bool,
    /// Read RAM usage (%).
    pub ram_percent: bool,
    /// Read NVIDIA GPU utilization (%).
    ///
    /// Note: on laptops with both an integrated GPU and a discrete NVIDIA GPU,
    /// querying NVML may wake or keep the discrete GPU awake, increasing
    /// battery usage.
    pub gpu_load: bool,
    /// Read NVIDIA GPU temperature (°C).
    ///
    /// Note: on laptops with both an integrated GPU and a discrete NVIDIA GPU,
    /// querying NVML temperature may wake or keep the discrete GPU awake,
    /// increasing battery usage.
    pub gpu_temp: bool,
    /// Read local system clock (`HH:MM:SS`).
    pub clock: bool,
}

/// One sample returned by [`SystemTelemetry::sample`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TelemetrySample {
    /// NVIDIA GPU temperature in degrees Celsius, if available.
    pub gpu_temp_c: Option<i16>,
    /// NVIDIA GPU utilization in percent (`0..=100`), if available.
    pub gpu_load_percent: Option<u8>,
    /// Overall CPU utilization in percent (`0..=100`).
    pub cpu_load_percent: Option<u8>,
    /// CPU / ACPI thermal zone temperature in degrees Celsius, if available.
    pub cpu_temp_c: Option<i16>,
    /// Physical memory utilization in percent (`0..=100`).
    pub ram_percent: Option<u8>,
    /// Local wall-clock time as `(hour, minute, second)`.
    pub clock: Option<(u8, u8, u8)>,
}

/// Stateful Windows telemetry reader owned by the device worker while OLED is active.
#[derive(Debug, Default)]
pub struct SystemTelemetry {
    last_cpu_ticks: Option<CpuTicks>,
    cpu_thermal: CpuThermalState,
    nvml: NvmlState,
}

impl SystemTelemetry {
    /// Creates a new telemetry reader; `nvml.dll` and PDH thermal queries are
    /// opened lazily on demand.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads only the metrics enabled in `request`.
    pub fn sample(&mut self, request: TelemetryRequest) -> TelemetrySample {
        let mut sample = TelemetrySample::default();
        if request.cpu_load {
            sample.cpu_load_percent = self.read_cpu_load();
        }
        if request.cpu_temp {
            sample.cpu_temp_c = self.cpu_thermal.read_cpu_temp();
        }
        if request.ram_percent {
            sample.ram_percent = read_ram_percent();
        }
        if request.clock {
            sample.clock = read_clock();
        }
        if request.gpu_load {
            sample.gpu_load_percent = self.nvml.read_gpu_load();
        }
        if request.gpu_temp {
            sample.gpu_temp_c = self.nvml.read_gpu_temp();
        }
        sample
    }

    /// Releases unused lazy resources. A failed CPU thermal zone or NVML start is
    /// forgotten, so it is tried again once when the metric is shown again (switched
    /// on, session unlocked, media ended); only a missing `nvml.dll` is remembered and
    /// not probed again.
    pub fn release_unused(&mut self, keep_cpu: bool, keep_nvml: bool) {
        if !keep_cpu {
            self.last_cpu_ticks = None;
            self.cpu_thermal = CpuThermalState::Unloaded;
        }
        if !keep_nvml && matches!(self.nvml, NvmlState::Ready(_) | NvmlState::Failed) {
            self.nvml = NvmlState::Unloaded;
        }
    }

    /// Releases all active telemetry resources (CPU tick baseline, PDH thermal
    /// query and loaded `nvml.dll`) and resets transient errors, while remembering
    /// if `nvml.dll` is not installed on this machine.
    pub fn pause(&mut self) {
        self.release_unused(false, false);
    }

    /// Reads overall CPU utilization using the delta from the previous sample.
    fn read_cpu_load(&mut self) -> Option<u8> {
        let current = read_cpu_ticks()?;
        let previous = self.last_cpu_ticks.replace(current)?;
        cpu_load_percent(previous, current)
    }
}

/// CPU ticks snapshot from `GetSystemTimes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CpuTicks {
    idle: u64,
    kernel: u64,
    user: u64,
}

/// Unit reported by a Windows `Thermal Zone Information` PDH counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ThermalScale {
    /// Tenths of a Kelvin (`High Precision Temperature`).
    TenthsKelvin,
    /// Whole Kelvin (`Temperature`).
    Kelvin,
}

/// Lazy Windows PDH reader for ACPI thermal zone temperatures.
#[derive(Debug, Default)]
enum CpuThermalState {
    #[default]
    Unloaded,
    Ready(CpuThermal),
    /// No readable thermal zone of the CPU was found: avoid re-opening PDH
    /// queries on every poll, but retry when the metric is shown again after a
    /// pause.
    Unavailable,
}

impl CpuThermalState {
    fn read_cpu_temp(&mut self) -> Option<i16> {
        if matches!(self, Self::Unloaded) {
            return if let Some((thermal, first)) = CpuThermal::open() {
                *self = Self::Ready(thermal);
                Some(first)
            } else {
                *self = Self::Unavailable;
                None
            };
        }
        match self {
            Self::Ready(thermal) => thermal.read_temp_c(),
            Self::Unloaded | Self::Unavailable => None,
        }
    }
}

/// Open Windows PDH query for `\Thermal Zone Information(*)`.
struct CpuThermal {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    scale: ThermalScale,
}

impl CpuThermal {
    /// Opens a PDH query for the first thermal zone counter that yields a valid
    /// temperature reading, returning both the open query and that first reading.
    fn open() -> Option<(Self, i16)> {
        let candidates = [
            (
                w!("\\Thermal Zone Information(*)\\High Precision Temperature"),
                ThermalScale::TenthsKelvin,
            ),
            (
                w!("\\Thermal Zone Information(*)\\Temperature"),
                ThermalScale::Kelvin,
            ),
        ];
        for (path, scale) in candidates {
            let mut query = PDH_HQUERY::default();
            // SAFETY: `query` is a live out-pointer and `PCWSTR::null()` opens a
            // real-time PDH query.
            if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &raw mut query) } != ERROR_SUCCESS.0 {
                return None;
            }
            let mut counter = PDH_HCOUNTER::default();
            // SAFETY: `query` is an open PDH query, `path` is a static UTF-16
            // counter path, and `counter` is a live out-pointer.
            let status = unsafe { PdhAddEnglishCounterW(query, path, 0, &raw mut counter) };
            let thermal = Self {
                query,
                counter,
                scale,
            };
            if status == ERROR_SUCCESS.0
                && let Some(first) = thermal.read_temp_c()
            {
                return Some((thermal, first));
            }
        }
        None
    }

    fn read_temp_c(&self) -> Option<i16> {
        // SAFETY: `self.query` is an open PDH query owned by `self`.
        if unsafe { PdhCollectQueryData(self.query) } != ERROR_SUCCESS.0 {
            return None;
        }
        let mut buffer_size = 0_u32;
        let mut item_count = 0_u32;
        // SAFETY: passing `None` queries the required buffer size for `self.counter`.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_LARGE,
                &raw mut buffer_size,
                &raw mut item_count,
                None,
            )
        };
        if status != PDH_MORE_DATA || buffer_size == 0 {
            return None;
        }
        let elem_size = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let slots = usize::try_from(buffer_size).ok()?.div_ceil(elem_size);
        let mut buffer = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); slots];
        let mut capacity_bytes = u32::try_from(slots.checked_mul(elem_size)?).ok()?;
        // SAFETY: `buffer` is properly aligned for `PDH_FMT_COUNTERVALUE_ITEM_W`
        // and has `capacity_bytes` bytes available (at least `buffer_size`).
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_LARGE,
                &raw mut capacity_bytes,
                &raw mut item_count,
                Some(buffer.as_mut_ptr()),
            )
        };
        if status != ERROR_SUCCESS.0 {
            return None;
        }
        let count = usize::try_from(item_count).ok()?.min(buffer.len());
        let mut zones = Vec::with_capacity(count);
        for item in &buffer[..count] {
            let valid = item.FmtValue.CStatus == PDH_CSTATUS_VALID_DATA
                || item.FmtValue.CStatus == PDH_CSTATUS_NEW_DATA;
            if !valid {
                continue;
            }
            // SAFETY: `PdhGetFormattedCounterArrayW` formatted `FmtValue` as
            // `PDH_FMT_LARGE`, so `largeValue` is the active union field.
            let raw = unsafe { item.FmtValue.Anonymous.largeValue };
            let Some(temp_c) = thermal_raw_to_celsius(raw, self.scale) else {
                continue;
            };
            // SAFETY: `szName` is a null-terminated UTF-16 string stored inside
            // `buffer` by `PdhGetFormattedCounterArrayW`.
            let name = unsafe { item.szName.to_string() }.unwrap_or_default();
            zones.push((name, temp_c));
        }
        select_cpu_thermal_zone(&zones)
    }
}

// SAFETY: `CpuThermal` owns its PDH query handle exclusively and is only
// accessed through `&mut self` on the worker thread; closing it from that
// thread is sound.
unsafe impl Send for CpuThermal {}

impl std::fmt::Debug for CpuThermal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CpuThermal")
            .field("scale", &self.scale)
            .finish_non_exhaustive()
    }
}

impl Drop for CpuThermal {
    fn drop(&mut self) {
        // SAFETY: `self.query` was opened in `CpuThermal::open` and is closed once.
        let _ = unsafe { PdhCloseQuery(self.query) };
    }
}

/// Why loading or initializing `nvml.dll` failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NvmlLoadError {
    /// `nvml.dll` is not present in `System32` (no NVIDIA driver installed).
    MissingLibrary,
    /// `nvml.dll` exists, but initialization failed (e.g. driver update in progress).
    Transient,
}

/// Lazy NVIDIA Management Library loader (`nvml.dll`).
#[derive(Debug, Default)]
enum NvmlState {
    #[default]
    Unloaded,
    Ready(Nvml),
    /// Transient init failure: avoid retrying on every poll, but retry after
    /// disabling/re-enabling GPU telemetry or unlocking the session.
    Failed,
    /// `nvml.dll` is missing from `System32`: do not re-probe.
    MissingLibrary,
}

impl NvmlState {
    fn ensure_loaded(&mut self) -> Option<&Nvml> {
        if matches!(self, Self::Unloaded) {
            *self = match Nvml::load() {
                Ok(nvml) => Self::Ready(nvml),
                Err(NvmlLoadError::MissingLibrary) => Self::MissingLibrary,
                Err(NvmlLoadError::Transient) => Self::Failed,
            };
        }
        match self {
            Self::Ready(nvml) => Some(nvml),
            Self::Unloaded | Self::Failed | Self::MissingLibrary => None,
        }
    }

    fn read_gpu_temp(&mut self) -> Option<i16> {
        self.ensure_loaded()?.gpu_temperature_c()
    }

    fn read_gpu_load(&mut self) -> Option<u8> {
        self.ensure_loaded()?.gpu_load_percent()
    }
}

/// Utilization percentages returned by `nvmlDeviceGetUtilizationRates`.
#[repr(C)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

type NvmlInitFn = unsafe extern "C" fn() -> u32;
type NvmlShutdownFn = unsafe extern "C" fn() -> u32;
type NvmlDeviceByIndexFn = unsafe extern "C" fn(u32, *mut *mut c_void) -> u32;
type NvmlDeviceTempFn = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> u32;
type NvmlDeviceUtilizationFn = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> u32;

/// Loaded `nvml.dll` handle and resolved function pointers.
struct Nvml {
    module: HMODULE,
    shutdown: NvmlShutdownFn,
    device_temp: NvmlDeviceTempFn,
    device_utilization: Option<NvmlDeviceUtilizationFn>,
    device: *mut c_void,
}

// SAFETY: NVML handles and loaded DLL symbols are process-global and thread-safe
// according to NVIDIA's NVML specification.
unsafe impl Send for Nvml {}

impl std::fmt::Debug for Nvml {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Nvml").finish_non_exhaustive()
    }
}

impl Nvml {
    fn load() -> Result<Self, NvmlLoadError> {
        // SAFETY: `w!("nvml.dll")` is a static null-terminated UTF-16 string;
        // `LOAD_LIBRARY_SEARCH_SYSTEM32` restricts loading to System32.
        let module = unsafe { LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .map_err(|err| {
                if err.code() == ERROR_MOD_NOT_FOUND.to_hresult() {
                    NvmlLoadError::MissingLibrary
                } else {
                    NvmlLoadError::Transient
                }
            })?;
        // SAFETY: `nvmlInit_v2` matches `NvmlInitFn` in NVIDIA's NVML C ABI.
        let Some(init) = (unsafe { load_symbol::<NvmlInitFn>(module, s!("nvmlInit_v2")) }) else {
            free_module(module);
            return Err(NvmlLoadError::Transient);
        };
        // SAFETY: `nvmlShutdown` matches `NvmlShutdownFn` in NVIDIA's NVML C ABI.
        let Some(shutdown) = (unsafe { load_symbol::<NvmlShutdownFn>(module, s!("nvmlShutdown")) })
        else {
            free_module(module);
            return Err(NvmlLoadError::Transient);
        };
        // SAFETY: `nvmlDeviceGetHandleByIndex_v2` matches `NvmlDeviceByIndexFn`.
        let Some(device_by_index) = (unsafe {
            load_symbol::<NvmlDeviceByIndexFn>(module, s!("nvmlDeviceGetHandleByIndex_v2"))
        }) else {
            free_module(module);
            return Err(NvmlLoadError::Transient);
        };
        // SAFETY: `nvmlDeviceGetTemperature` matches `NvmlDeviceTempFn`.
        let Some(device_temp) =
            (unsafe { load_symbol::<NvmlDeviceTempFn>(module, s!("nvmlDeviceGetTemperature")) })
        else {
            free_module(module);
            return Err(NvmlLoadError::Transient);
        };
        // SAFETY: `nvmlDeviceGetUtilizationRates` matches `NvmlDeviceUtilizationFn`.
        let device_utilization = unsafe {
            load_symbol::<NvmlDeviceUtilizationFn>(module, s!("nvmlDeviceGetUtilizationRates"))
        };
        // SAFETY: `init` was resolved from `nvml.dll` with the NVML C ABI.
        if unsafe { init() } != NVML_SUCCESS {
            free_module(module);
            return Err(NvmlLoadError::Transient);
        }
        let mut device: *mut c_void = std::ptr::null_mut();
        // SAFETY: NVML is initialized and `device` is a valid out-pointer.
        if unsafe { device_by_index(0, &raw mut device) } != NVML_SUCCESS || device.is_null() {
            // SAFETY: NVML was initialized above and is shut down once here.
            let _ = unsafe { shutdown() };
            free_module(module);
            return Err(NvmlLoadError::Transient);
        }
        Ok(Self {
            module,
            shutdown,
            device_temp,
            device_utilization,
            device,
        })
    }

    /// Reads the GPU die temperature in degrees Celsius via NVML.
    ///
    /// Note: on dual-GPU laptops, calling `nvmlDeviceGetTemperature` may wake
    /// or keep the discrete NVIDIA GPU awake.
    fn gpu_temperature_c(&self) -> Option<i16> {
        let mut temp_c = 0_u32;
        // SAFETY: NVML is initialized, `self.device` is valid, and `temp_c` is a live local.
        let status =
            unsafe { (self.device_temp)(self.device, NVML_TEMPERATURE_GPU, &raw mut temp_c) };
        if status != NVML_SUCCESS {
            return None;
        }
        i16::try_from(temp_c).ok()
    }

    /// Reads the GPU core utilization in percent (`0..=100`) via NVML.
    fn gpu_load_percent(&self) -> Option<u8> {
        let device_utilization = self.device_utilization?;
        let mut utilization = NvmlUtilization { gpu: 0, memory: 0 };
        // SAFETY: NVML is initialized, `self.device` is valid, and `utilization` is a live local.
        let status = unsafe { device_utilization(self.device, &raw mut utilization) };
        if status != NVML_SUCCESS {
            return None;
        }
        u8::try_from(utilization.gpu.min(100)).ok()
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        // SAFETY: NVML was initialized in `Nvml::load` and is shut down once.
        let _ = unsafe { (self.shutdown)() };
        free_module(self.module);
    }
}

/// Releases a loaded Win32 DLL handle.
fn free_module(module: HMODULE) {
    // SAFETY: `module` was returned by `LoadLibraryExW` and is freed once.
    let _ = unsafe { FreeLibrary(module) };
}

/// Resolves a function pointer `F` from `module`.
///
/// # Safety
///
/// `F` must be the exact `extern "C"` function pointer signature exported by
/// `module` under `name`, and the returned function pointer must not be called
/// after `module` is freed.
unsafe fn load_symbol<F: Copy>(module: HMODULE, name: PCSTR) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<*const c_void>()) };
    // SAFETY: `module` is an open HMODULE and `name` is a null-terminated ASCII string.
    let proc = unsafe { GetProcAddress(module, name) }?;
    // SAFETY: caller guarantees `F` matches the exported C function signature
    // and has the same size as a pointer.
    Some(unsafe { transmute_copy::<*const c_void, F>(&(proc as *const c_void)) })
}

/// Reads cumulative CPU idle, kernel, and user times from Windows.
fn read_cpu_ticks() -> Option<CpuTicks> {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: `idle`, `kernel`, and `user` are live locals for `GetSystemTimes`.
    unsafe {
        GetSystemTimes(
            Some(&raw mut idle),
            Some(&raw mut kernel),
            Some(&raw mut user),
        )
    }
    .ok()?;
    Some(CpuTicks {
        idle: filetime_to_u64(idle),
        kernel: filetime_to_u64(kernel),
        user: filetime_to_u64(user),
    })
}

/// Converts a Win32 `FILETIME` into a 64-bit tick counter.
fn filetime_to_u64(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// Reads overall physical memory usage percentage from Windows.
fn read_ram_percent() -> Option<u8> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of_u32::<MEMORYSTATUSEX>(),
        ..MEMORYSTATUSEX::default()
    };
    // SAFETY: `status` is a live local with `dwLength` initialized.
    unsafe { GlobalMemoryStatusEx(&raw mut status) }.ok()?;
    u8::try_from(status.dwMemoryLoad.min(100)).ok()
}

/// Reads local wall-clock `(hour, minute, second)` from Windows.
fn read_clock() -> Option<(u8, u8, u8)> {
    // SAFETY: plain Win32 call returning local system time by value.
    let time = unsafe { GetLocalTime() };
    Some((
        u8::try_from(time.wHour).ok()?,
        u8::try_from(time.wMinute).ok()?,
        u8::try_from(time.wSecond).ok()?,
    ))
}

/// Computes overall CPU utilization percent from two `GetSystemTimes` snapshots.
fn cpu_load_percent(previous: CpuTicks, current: CpuTicks) -> Option<u8> {
    let idle = current.idle.checked_sub(previous.idle)?;
    let kernel = current.kernel.checked_sub(previous.kernel)?;
    let user = current.user.checked_sub(previous.user)?;
    // On Windows, `kernel` includes `idle`.
    let total = kernel.checked_add(user)?;
    if total == 0 {
        return None;
    }
    let busy = total.saturating_sub(idle);
    let rounded = (busy.saturating_mul(100).saturating_add(total / 2)) / total;
    u8::try_from(rounded.min(100)).ok()
}

/// Converts a raw Windows thermal zone counter value into degrees Celsius,
/// returning `None` for out-of-range or placeholder values.
fn thermal_raw_to_celsius(raw: i64, scale: ThermalScale) -> Option<i16> {
    let celsius = match scale {
        ThermalScale::TenthsKelvin => {
            let scaled = raw.checked_mul(10)?.checked_sub(27_315)?;
            scaled.checked_add(50)?.div_euclid(100)
        }
        ThermalScale::Kelvin => raw.checked_sub(273)?,
    };
    let celsius = i16::try_from(celsius).ok()?;
    (MIN_VALID_CPU_TEMP_C..=MAX_VALID_CPU_TEMP_C)
        .contains(&celsius)
        .then_some(celsius)
}

/// Returns the temperature of the hottest ACPI thermal zone named after the CPU.
/// Other zones are ignored: they can be the mainboard, the battery or a fixed
/// value from the firmware.
fn select_cpu_thermal_zone(zones: &[(String, i16)]) -> Option<i16> {
    let is_cpu_zone = |name: &str| {
        let lower = name.to_ascii_lowercase();
        lower.contains("cpu") || lower.contains("proc") || lower.contains("pkg")
    };
    zones
        .iter()
        .filter(|(name, _)| is_cpu_zone(name))
        .map(|&(_, temp)| temp)
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_load_percent_from_tick_deltas_computes_rounded_percentage() {
        let before = CpuTicks {
            idle: 1000,
            kernel: 2000,
            user: 500,
        };
        let after = CpuTicks {
            idle: 1250,
            kernel: 2750,
            user: 750,
        };

        // total delta = (750 + 250) = 1000; idle delta = 250; busy = 750 -> 75%.
        assert_eq!(cpu_load_percent(before, after), Some(75));
        assert_eq!(cpu_load_percent(before, before), None);
    }

    #[test]
    fn system_telemetry_reads_ram_and_clock_natively() {
        let mut telemetry = SystemTelemetry::new();
        let sample = telemetry.sample(TelemetryRequest {
            ram_percent: true,
            clock: true,
            ..TelemetryRequest::default()
        });

        assert!(sample.ram_percent.is_some_and(|pct| pct <= 100));
        assert!(
            sample
                .clock
                .is_some_and(|(h, m, s)| h < 24 && m < 60 && s <= 60)
        );
    }

    #[test]
    fn thermal_raw_to_celsius_converts_kelvin_scales_and_rejects_bogus_values() {
        assert_eq!(
            thermal_raw_to_celsius(3200, ThermalScale::TenthsKelvin),
            Some(47)
        );
        assert_eq!(thermal_raw_to_celsius(320, ThermalScale::Kelvin), Some(47));
        assert_eq!(thermal_raw_to_celsius(0, ThermalScale::TenthsKelvin), None);
        assert_eq!(
            thermal_raw_to_celsius(2730, ThermalScale::TenthsKelvin),
            None
        );
        assert_eq!(thermal_raw_to_celsius(273, ThermalScale::Kelvin), None);
        assert_eq!(
            thermal_raw_to_celsius(5000, ThermalScale::TenthsKelvin),
            None
        );
    }

    #[test]
    fn select_cpu_thermal_zone_takes_the_hottest_cpu_zone_and_no_other() {
        let zones = vec![
            (r"\_TZ.THRM".to_owned(), 42),
            (r"\_TZ.CPUZ".to_owned(), 58),
            (r"\_TZ.PKG0".to_owned(), 61),
            (r"\_TZ.BAT0".to_owned(), 70),
        ];
        assert_eq!(select_cpu_thermal_zone(&zones), Some(61));

        let generic = vec![(r"\_TZ.TZ00".to_owned(), 45), (r"\_TZ.TZ01".to_owned(), 53)];
        assert_eq!(select_cpu_thermal_zone(&generic), None);
        assert_eq!(select_cpu_thermal_zone(&[]), None);
    }

    #[test]
    fn failures_reset_on_pause_while_a_missing_nvml_library_stays() {
        let mut transient = SystemTelemetry {
            last_cpu_ticks: None,
            cpu_thermal: CpuThermalState::Unavailable,
            nvml: NvmlState::Failed,
        };
        // Polls while the metrics are shown do not try again.
        transient.release_unused(true, true);
        assert!(matches!(transient.nvml, NvmlState::Failed));
        assert!(matches!(
            transient.cpu_thermal,
            CpuThermalState::Unavailable
        ));

        transient.pause();
        assert!(matches!(transient.nvml, NvmlState::Unloaded));
        assert!(matches!(transient.cpu_thermal, CpuThermalState::Unloaded));

        let mut missing = SystemTelemetry {
            last_cpu_ticks: None,
            cpu_thermal: CpuThermalState::Unloaded,
            nvml: NvmlState::MissingLibrary,
        };
        missing.pause();
        assert!(matches!(missing.nvml, NvmlState::MissingLibrary));
    }
}
