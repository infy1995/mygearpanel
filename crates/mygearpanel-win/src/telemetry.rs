//! Lightweight native Windows hardware telemetry for live OLED displays.
//!
//! Reads only the metrics requested in [`TelemetryRequest`], without any new
//! dependency or background service:
//! - CPU load (%) via `GetSystemTimes`
//! - RAM usage (%) via `GlobalMemoryStatusEx`
//! - Local clock (`HH:MM:SS`) via `GetLocalTime`
//! - NVIDIA GPU temperature (°C) via dynamically loaded `nvml.dll`

use std::ffi::c_void;
use std::mem::{size_of, transmute_copy};

use windows::Win32::Foundation::{ERROR_MOD_NOT_FOUND, FILETIME, FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::SystemInformation::{
    GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::{PCSTR, s, w};

use crate::window::size_of_u32;

/// NVML temperature sensor index for the GPU die (`NVML_TEMPERATURE_GPU`).
const NVML_TEMPERATURE_GPU: u32 = 0;

/// NVML success return code (`NVML_SUCCESS`).
const NVML_SUCCESS: u32 = 0;

/// Which native metrics [`SystemTelemetry::sample`] should read.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag independently enables one telemetry metric"
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TelemetryRequest {
    /// Read overall CPU load (%).
    pub cpu_load: bool,
    /// Read RAM usage (%).
    pub ram_percent: bool,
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
    /// Overall CPU utilization in percent (`0..=100`).
    pub cpu_load_percent: Option<u8>,
    /// Physical memory utilization in percent (`0..=100`).
    pub ram_percent: Option<u8>,
    /// Local wall-clock time as `(hour, minute, second)`.
    pub clock: Option<(u8, u8, u8)>,
}

/// Stateful Windows telemetry reader owned by the device worker while OLED is active.
#[derive(Debug, Default)]
pub struct SystemTelemetry {
    last_cpu_ticks: Option<CpuTicks>,
    nvml: NvmlState,
}

impl SystemTelemetry {
    /// Creates a new telemetry reader; `nvml.dll` is loaded lazily on demand.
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
        if request.ram_percent {
            sample.ram_percent = read_ram_percent();
        }
        if request.clock {
            sample.clock = read_clock();
        }
        if request.gpu_temp {
            sample.gpu_temp_c = self.nvml.read_gpu_temp();
        }
        sample
    }

    /// Releases unused lazy resources while preserving permanent
    /// missing-library latches (`nvml.dll` not installed is not re-probed,
    /// whereas a transient NVML init failure is cleared so re-enabling GPU
    /// temperature or unlocking the session retries once).
    pub fn release_unused(&mut self, keep_cpu_load: bool, keep_gpu_temp: bool) {
        if !keep_cpu_load {
            self.last_cpu_ticks = None;
        }
        if !keep_gpu_temp && matches!(self.nvml, NvmlState::Ready(_) | NvmlState::Failed) {
            self.nvml = NvmlState::Unloaded;
        }
    }

    /// Releases all active telemetry resources (CPU tick baseline and loaded
    /// `nvml.dll`) and resets transient NVML errors, while remembering if
    /// `nvml.dll` is not installed on this machine.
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
    fn read_gpu_temp(&mut self) -> Option<i16> {
        if matches!(self, Self::Unloaded) {
            *self = match Nvml::load() {
                Ok(nvml) => Self::Ready(nvml),
                Err(NvmlLoadError::MissingLibrary) => Self::MissingLibrary,
                Err(NvmlLoadError::Transient) => Self::Failed,
            };
        }
        match self {
            Self::Ready(nvml) => nvml.gpu_temperature_c(),
            Self::Unloaded | Self::Failed | Self::MissingLibrary => None,
        }
    }
}

type NvmlInitFn = unsafe extern "C" fn() -> u32;
type NvmlShutdownFn = unsafe extern "C" fn() -> u32;
type NvmlDeviceByIndexFn = unsafe extern "C" fn(u32, *mut *mut c_void) -> u32;
type NvmlDeviceTempFn = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> u32;

/// Loaded `nvml.dll` handle and resolved function pointers.
struct Nvml {
    module: HMODULE,
    shutdown: NvmlShutdownFn,
    device_temp: NvmlDeviceTempFn,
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
    fn nvml_transient_failure_resets_on_pause_while_missing_library_stays_latched() {
        let mut transient = SystemTelemetry {
            last_cpu_ticks: None,
            nvml: NvmlState::Failed,
        };
        transient.pause();
        assert!(matches!(transient.nvml, NvmlState::Unloaded));

        let mut missing = SystemTelemetry {
            last_cpu_ticks: None,
            nvml: NvmlState::MissingLibrary,
        };
        missing.pause();
        assert!(matches!(missing.nvml, NvmlState::MissingLibrary));
    }
}
