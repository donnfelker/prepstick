# Free space from statvfs on macOS and Linux

- Date: 2026-11-14
- Status: accepted

## Decision

`profile::free_space` uses `statvfs` (`f_bavail * f_frsize`) on Unix, on the nearest folder that exists. Windows keeps the sysinfo disk list.

## Why

On the dev Mac the launcher hung at start, before it wrote a log line or opened the app. A sample showed it inside `sysinfo::Disks::new_with_refreshed_list`, which calls `CFURLCopyResourcePropertiesForKeys` for every mounted volume; that asks the CacheDelete daemon (`deleted`) for "available space", and the daemon was stuck in an uninterruptible state, so the XPC call never returned. A buyer's Mac can be in the same state, and the launcher would then do nothing at all.

`statvfs` is one system call on the data folder's own volume and does not involve the daemon. It does not count purgeable space, so it can report less free space than Finder. That only makes the low-space check and the local model copy check more careful, which is the safe side.

Found while building Workstream A (vision); it blocked every real launch on this machine.
