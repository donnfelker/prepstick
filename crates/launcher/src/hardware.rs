//! Host detection: OS, CPU, RAM, GPUs, and which GPU runtimes are present.
//!
//! Nothing here needs admin rights or extra installs. GPU runtimes are probed by
//! loading their driver library (Vulkan loader, NVIDIA driver) and unloading it again.
//! Parsing and classification are plain functions so they can be tested anywhere.

use prepstick_common::{CpuFeatures, GpuInfo, HostInfo};

/// Which GPU runtimes the host has. Kept out of [`HostInfo`] because only the
/// launcher needs it (to order engine builds).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Accel {
    pub metal: bool,
    pub vulkan: bool,
    pub cuda: bool,
}

pub fn os_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "macos",
        _ => "linux",
    }
}

pub fn arch_name() -> &'static str {
    std::env::consts::ARCH
}

pub fn cpu_features() -> CpuFeatures {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    let avx2 = std::arch::is_x86_feature_detected!("avx2");
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    let avx2 = false;
    #[cfg(target_arch = "aarch64")]
    let neon = std::arch::is_aarch64_feature_detected!("neon");
    #[cfg(not(target_arch = "aarch64"))]
    let neon = false;
    CpuFeatures { avx2, neon }
}

pub fn is_apple_silicon(os: &str, arch: &str) -> bool {
    os == "macos" && arch == "aarch64"
}

/// Map a vendor string or PCI vendor id to "nvidia", "amd", "intel", "apple", or "unknown".
pub fn classify_vendor(raw: &str) -> &'static str {
    let s = raw.trim().to_ascii_lowercase();
    let s = s.strip_prefix("0x").unwrap_or(&s);
    if s.contains("nvidia") || s == "10de" {
        "nvidia"
    } else if s.contains("amd") || s.contains("advanced micro") || s.contains("ati ") || s == "1002"
    {
        "amd"
    } else if s.contains("intel") || s == "8086" {
        "intel"
    } else if s.contains("apple") || s == "106b" {
        "apple"
    } else {
        "unknown"
    }
}

/// Build a [`GpuInfo`] from what the OS reports. The vendor comes from the vendor
/// field when it is recognised, else from the model name.
pub fn gpu_from_parts(vendor: Option<&str>, model: Option<&str>, vram: Option<u64>) -> GpuInfo {
    let mut v = vendor.map(classify_vendor).unwrap_or("unknown");
    if v == "unknown" {
        v = model.map(classify_vendor).unwrap_or("unknown");
    }
    GpuInfo {
        name: model
            .filter(|m| !m.trim().is_empty())
            .unwrap_or("unknown")
            .trim()
            .to_string(),
        vendor: v.to_string(),
        vram_bytes: vram.filter(|&b| b > 0),
    }
}

/// Software renderers (llvmpipe, Microsoft Basic Render Driver) are not real GPUs.
pub fn is_software_gpu(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("llvmpipe")
        || n.contains("lavapipe")
        || n.contains("softpipe")
        || n.contains("basic render")
        || n.contains("swiftshader")
}

/// Assemble the GPU list. On Apple Silicon the GPU is part of the chip, so when the
/// OS lists nothing the CPU brand ("Apple M2") names it.
pub fn finish_gpus(mut gpus: Vec<GpuInfo>, apple_silicon: bool, cpu_brand: &str) -> Vec<GpuInfo> {
    gpus.retain(|g| !is_software_gpu(&g.name));
    if apple_silicon && gpus.is_empty() {
        gpus.push(GpuInfo {
            name: cpu_brand.to_string(),
            vendor: "apple".into(),
            vram_bytes: None,
        });
    }
    gpus
}

fn list_gpus() -> Vec<GpuInfo> {
    // sysinfo reads DXGI on Windows, sysfs plus the Vulkan and NVML libraries on Linux,
    // and IOKit on macOS. None of that needs admin rights.
    let Ok(gpus) = sysinfo::Gpus::new_with_refreshed_list() else {
        return Vec::new();
    };
    gpus.iter()
        .map(|g| gpu_from_parts(g.vendor(), g.model(), g.total_memory()))
        .collect()
}

/// Probe GPU runtimes. Metal ships with every supported Mac.
pub fn probe_accel(os: &str) -> Accel {
    if os == "macos" {
        return Accel {
            metal: true,
            ..Accel::default()
        };
    }
    Accel {
        metal: false,
        vulkan: probe::library_loads(if cfg!(windows) {
            "vulkan-1.dll"
        } else {
            "libvulkan.so.1"
        }),
        cuda: probe::library_loads(if cfg!(windows) {
            "nvcuda.dll"
        } else {
            "libcuda.so.1"
        }),
    }
}

/// Full detection. Takes a moment (GPU enumeration), so call it from a blocking task.
pub fn detect() -> (HostInfo, Accel) {
    use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};

    let os = os_name();
    let arch = arch_name();
    let sys = System::new_with_specifics(
        RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::nothing())
            .with_memory(MemoryRefreshKind::nothing().with_ram()),
    )
    .ok();
    let total_ram_bytes = sys.as_ref().map(|s| s.total_memory()).unwrap_or(0);
    let cpu_brand = sys
        .as_ref()
        .and_then(|s| s.cpus().first().map(|c| c.brand().trim().to_string()))
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "unknown".into());
    let os_version = System::long_os_version().ok();
    let apple_silicon = is_apple_silicon(os, arch);
    let gpus = finish_gpus(list_gpus(), apple_silicon, &cpu_brand);
    let accel = probe_accel(os);
    let host = HostInfo {
        os: os.into(),
        arch: arch.into(),
        os_version,
        cpu_brand,
        cpu_features: cpu_features(),
        total_ram_bytes,
        unified_memory: apple_silicon,
        gpus,
    };
    (host, accel)
}

#[cfg(target_os = "linux")]
mod probe {
    use std::ffi::CString;

    pub fn library_loads(name: &str) -> bool {
        let Ok(c) = CString::new(name) else {
            return false;
        };
        // SAFETY: dlopen with a valid C string; the handle is closed right away.
        unsafe {
            let h = libc::dlopen(c.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
            if h.is_null() {
                return false;
            }
            libc::dlclose(h);
        }
        true
    }
}

#[cfg(windows)]
mod probe {
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };

    pub fn library_loads(name: &str) -> bool {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: valid null-terminated wide string. AS_DATAFILE maps the DLL without
        // running its code; SEARCH_SYSTEM32 ignores DLLs planted next to the exe.
        unsafe {
            let h = LoadLibraryExW(
                wide.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if h.is_null() {
                return false;
            }
            FreeLibrary(h);
        }
        true
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod probe {
    pub fn library_loads(_name: &str) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendors() {
        assert_eq!(classify_vendor("NVIDIA Corporation"), "nvidia");
        assert_eq!(classify_vendor("0x10de"), "nvidia");
        assert_eq!(
            classify_vendor("Advanced Micro Devices, Inc. [AMD/ATI]"),
            "amd"
        );
        assert_eq!(classify_vendor("1002"), "amd");
        assert_eq!(classify_vendor("Intel(R) UHD Graphics 620"), "intel");
        assert_eq!(classify_vendor("8086"), "intel");
        assert_eq!(classify_vendor("Apple"), "apple");
        assert_eq!(classify_vendor("Matrox"), "unknown");
    }

    #[test]
    fn gpu_parts_fall_back_to_model_name() {
        let g = gpu_from_parts(Some("0x1234"), Some("NVIDIA GeForce RTX 3060"), Some(0));
        assert_eq!(g.vendor, "nvidia");
        assert_eq!(g.vram_bytes, None);
        let g = gpu_from_parts(None, None, Some(8 << 30));
        assert_eq!(g.name, "unknown");
        assert_eq!(g.vram_bytes, Some(8 << 30));
    }

    #[test]
    fn apple_silicon_gpu_and_software_filter() {
        let soft = gpu_from_parts(None, Some("llvmpipe (LLVM 15.0.7, 256 bits)"), None);
        assert!(finish_gpus(vec![soft.clone()], false, "x").is_empty());
        let g = finish_gpus(vec![soft], true, "Apple M2");
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].vendor, "apple");
        assert_eq!(g[0].name, "Apple M2");
        assert!(is_apple_silicon("macos", "aarch64"));
        assert!(!is_apple_silicon("macos", "x86_64"));
    }

    #[test]
    fn detect_runs_on_this_host() {
        let (host, accel) = detect();
        assert_eq!(host.os, os_name());
        assert!(host.total_ram_bytes > 0);
        if host.os == "macos" {
            assert!(accel.metal);
        }
    }
}
