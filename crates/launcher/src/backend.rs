//! Which engine builds to try, in order.

use std::path::{Path, PathBuf};

use prepstick_common::{EngineBackend, StickPaths};

use crate::hardware::Accel;

/// Preferred order for this host, before checking which builds are on the stick.
///
/// macOS ships one build (Metal, which also runs on the CPU). Windows and Linux try
/// CUDA, then Vulkan, then CPU builds. CPU-baseline is always last so something runs.
pub fn preferred_order(os: &str, accel: Accel, avx2: bool) -> Vec<EngineBackend> {
    if os == "macos" {
        return vec![EngineBackend::Metal];
    }
    let mut out = Vec::new();
    if accel.cuda {
        out.push(EngineBackend::Cuda);
    }
    if accel.vulkan {
        out.push(EngineBackend::Vulkan);
    }
    if avx2 {
        out.push(EngineBackend::CpuAvx2);
    }
    out.push(EngineBackend::CpuBaseline);
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub backend: EngineBackend,
    pub exe: PathBuf,
}

/// Folder holding one CPU build with every `ggml-cpu-<microarch>` variant, which ggml
/// picks from at startup (`docs/engine.md`). Accepted for both CPU backends.
pub const SHARED_CPU_FOLDER: &str = "engine-cpu";

/// Where a backend's build may live: [`StickPaths::engine_candidates`], plus the shared
/// `engine-cpu/` folder for the CPU backends.
pub fn engine_paths(
    paths: &StickPaths,
    backend: EngineBackend,
    exe_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut out = paths.engine_candidates(backend, exe_dir);
    if !backend.is_gpu() {
        let extra: Vec<PathBuf> = out
            .iter()
            .filter_map(|p| {
                let exe = p.file_name()?;
                Some(p.parent()?.parent()?.join(SHARED_CPU_FOLDER).join(exe))
            })
            .collect();
        out.extend(extra);
    }
    out
}

/// True when `path` is a file this process may execute. On Unix this asks the kernel
/// with `access(X_OK)`, which fails on `noexec` mounts (common for USB sticks on
/// Linux desktops), so the launcher moves on to the copy in `~/.cache/prepstick/`.
pub fn is_runnable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: `c` is a valid NUL-terminated path for the duration of the call.
        unsafe { libc::access(c.as_ptr(), libc::X_OK) == 0 }
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Turn the preferred order into builds that exist. `--backend` replaces the order
/// with that one build. For each backend, the first existing path wins; a binary
/// already picked for an earlier backend is not tried twice.
pub fn resolve(
    order: &[EngineBackend],
    forced: Option<EngineBackend>,
    paths: &StickPaths,
    exe_dir: Option<&Path>,
    exists: impl Fn(&Path) -> bool,
) -> Vec<Candidate> {
    let forced_order;
    let order = match forced {
        Some(b) => {
            forced_order = [b];
            &forced_order[..]
        }
        None => order,
    };
    let mut out: Vec<Candidate> = Vec::new();
    for &backend in order {
        if let Some(exe) = engine_paths(paths, backend, exe_dir)
            .into_iter()
            .find(|p| exists(p))
            && !out.iter().any(|c| c.exe == exe)
        {
            out.push(Candidate { backend, exe });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use EngineBackend::*;

    #[test]
    fn order_per_host() {
        let all = Accel {
            metal: false,
            vulkan: true,
            cuda: true,
        };
        assert_eq!(
            preferred_order("windows", all, true),
            vec![Cuda, Vulkan, CpuAvx2, CpuBaseline]
        );
        assert_eq!(
            preferred_order("linux", Accel::default(), false),
            vec![CpuBaseline]
        );
        let vk = Accel {
            vulkan: true,
            ..Accel::default()
        };
        assert_eq!(
            preferred_order("linux", vk, true),
            vec![Vulkan, CpuAvx2, CpuBaseline]
        );
        let mac = Accel {
            metal: true,
            ..Accel::default()
        };
        assert_eq!(preferred_order("macos", mac, false), vec![Metal]);
    }

    #[test]
    fn skips_missing_builds_and_uses_exe_dir() {
        let paths = StickPaths::new("/stick");
        let exe_dir = Path::new("/cache");
        let present = [
            paths.engine_candidates(CpuAvx2, None)[0].clone(),
            paths.engine_candidates(CpuBaseline, Some(exe_dir))[1].clone(),
        ];
        let got = resolve(
            &[Cuda, Vulkan, CpuAvx2, CpuBaseline],
            None,
            &paths,
            Some(exe_dir),
            |p| present.iter().any(|x| x == p),
        );
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].backend, CpuAvx2);
        assert_eq!(got[0].exe, present[0]);
        assert_eq!(got[1].backend, CpuBaseline);
        assert_eq!(got[1].exe, present[1]);
    }

    #[test]
    fn shared_cpu_folder_counts_once() {
        let paths = StickPaths::new("/stick");
        let shared = paths
            .bin()
            .join(SHARED_CPU_FOLDER)
            .join(prepstick_common::paths::ENGINE_EXE);
        let got = resolve(&[Vulkan, CpuAvx2, CpuBaseline], None, &paths, None, |p| {
            p == shared
        });
        assert_eq!(
            got,
            vec![Candidate {
                backend: CpuAvx2,
                exe: shared
            }]
        );
    }

    #[test]
    fn forced_backend_is_the_only_candidate() {
        let paths = StickPaths::new("/stick");
        let got = resolve(&[Cuda, CpuBaseline], Some(Vulkan), &paths, None, |_| true);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].backend, Vulkan);
        let none = resolve(&[CpuBaseline], Some(Vulkan), &paths, None, |_| false);
        assert!(none.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn non_executable_engine_is_not_runnable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("llama-server");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!is_runnable(&exe));
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(is_runnable(&exe));
        assert!(!is_runnable(&dir.path().join("missing")));
    }
}
