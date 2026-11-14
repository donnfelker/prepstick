# Free space check asks only the stick's own disk

- Date: 2026-11-14
- Status: accepted

## Decision

`profile::free_space` calls `statvfs` (Unix) or `GetDiskFreeSpaceExW` (Windows) on the data folder, or its nearest existing parent. It no longer lists every disk with `sysinfo::Disks`.

## Why

Listing every mounted disk stalled the launcher on a development Mac (a mounted exFAT image and simulator volumes). A stale network share or a slow USB volume on a user's computer can do the same, and the launcher must never hang at start. One call on one path is all the check needs. The longest-mount-point matching code went with it.

## Follow-up

None.
