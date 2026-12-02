# Engine dies when the launcher dies

- Date: 2026-11-05
- Status: accepted

## Decision

- All OSes: `kill_on_drop`, and the launcher kills the engine on Quit, ctrl-c, stick removal, and model switch. The engine pid goes in `data/engine.pid`; the next launch kills a leftover process with that pid if its name starts with `llama-server`.
- Windows: the engine joins a Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. The handle is never closed, so the OS kills the engine when the launcher exits for any reason. The engine starts with `CREATE_NO_WINDOW`.
- Linux: `PR_SET_PDEATHSIG(SIGKILL)` in the child before exec, plus a check that the parent is still alive.
- macOS: no parent-death signal exists. The launcher also handles SIGTERM and SIGHUP. If the launcher is killed with SIGKILL, the engine stays up until the next launch cleans it up through the pid file.

## Why

These are the cheapest OS mechanisms that need no helper process. On macOS a watchdog process or a wrapper script would cover SIGKILL, but adds a moving part for a rare case.
