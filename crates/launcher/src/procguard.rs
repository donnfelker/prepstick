//! Make sure llama-server dies when the launcher dies.
//!
//! - Windows: every engine process joins a Job Object created with
//!   `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. The launcher never closes the job handle, so the
//!   OS closes it when the launcher exits for any reason (crash or Task Manager included),
//!   and that kills the engine. The engine also gets `CREATE_NO_WINDOW` so no console
//!   window flashes up.
//! - Linux: `PR_SET_PDEATHSIG(SIGKILL)` in the child before exec. The kernel sends the
//!   signal when the thread that spawned the child exits; spawns happen on tokio worker
//!   threads, which live as long as the runtime (the whole run).
//! - macOS has no parent-death signal. The launcher kills the engine on every normal exit
//!   path (`kill_on_drop`, Quit, ctrl-c, SIGTERM, SIGHUP, stick removal), and if the
//!   launcher is killed outright, the next launch kills the leftover engine using the pid
//!   it saved in `data/engine.pid` (see [`kill_stale`]).

use std::path::Path;

use tokio::process::{Child, Command};

/// Adjust the command before spawning.
pub fn prepare(cmd: &mut Command) {
    #[cfg(target_os = "linux")]
    {
        let parent = std::process::id();
        // SAFETY: only async-signal-safe libc calls between fork and exec.
        unsafe {
            cmd.pre_exec(move || {
                if libc::prctl(
                    libc::PR_SET_PDEATHSIG,
                    libc::SIGKILL as libc::c_ulong,
                    0,
                    0,
                    0,
                ) != 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                // The parent may have died before prctl ran.
                if libc::getppid() as u32 != parent {
                    libc::_exit(1);
                }
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = cmd;
    }
}

/// Tie a spawned child to the launcher's lifetime (Windows Job Object; no-op elsewhere).
pub fn adopt(child: &Child) {
    #[cfg(windows)]
    win::assign(child);
    #[cfg(not(windows))]
    let _ = child;
}

/// Record the engine pid so a later launch can clean up after a killed launcher.
pub fn write_pid(pid_file: &Path, pid: u32) {
    if let Err(e) = std::fs::write(pid_file, pid.to_string()) {
        tracing::debug!("could not write {}: {e}", pid_file.display());
    }
}

pub fn clear_pid(pid_file: &Path) {
    let _ = std::fs::remove_file(pid_file);
}

/// Kill an engine left running by a launcher that was killed, if the saved pid still
/// belongs to a `llama-server` process.
pub fn kill_stale(pid_file: &Path) {
    let Some(pid) = std::fs::read_to_string(pid_file)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
    else {
        return;
    };
    clear_pid(pid_file);
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let Ok(mut sys) = System::new() else {
        return;
    };
    let pid = Pid::from_u32(pid);
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    if let Some(p) = sys.process(pid)
        && ["llama-server", "whisper-server"]
            .iter()
            .any(|n| p.name().to_string_lossy().starts_with(n))
    {
        tracing::warn!("stopping a leftover engine from an earlier run (pid {pid})");
        p.kill();
    }
}

#[cfg(windows)]
mod win {
    use std::sync::OnceLock;

    use tokio::process::Child;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    // Stored as usize because raw handles are not Send/Sync.
    static JOB: OnceLock<usize> = OnceLock::new();

    fn job() -> Option<HANDLE> {
        let h = *JOB.get_or_init(|| {
            // SAFETY: plain Win32 calls with valid arguments. The handle is never closed
            // on purpose: closing happens when the launcher process ends.
            unsafe {
                let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if h.is_null() {
                    return 0;
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    h,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const core::ffi::c_void,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if ok == 0 {
                    return 0;
                }
                h as usize
            }
        });
        (h != 0).then_some(h as HANDLE)
    }

    pub fn assign(child: &Child) {
        let (Some(job), Some(raw)) = (job(), child.raw_handle()) else {
            tracing::warn!("could not put the engine in a job object");
            return;
        };
        // SAFETY: both handles are valid for the duration of the call.
        let ok = unsafe { AssignProcessToJobObject(job, raw as HANDLE) };
        if ok == 0 {
            tracing::warn!(
                "could not put the engine in a job object: {}",
                std::io::Error::last_os_error()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_pid_file_for_a_non_engine_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("engine.pid");
        // Our own pid is not llama-server, so nothing is killed; the file is removed.
        write_pid(&pid_file, std::process::id());
        kill_stale(&pid_file);
        assert!(!pid_file.exists());
        kill_stale(&pid_file);
    }
}
