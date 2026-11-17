# Update journal format 1 is frozen, and a later journal hands off

- Date: 2026-11-16
- Status: accepted

## Decision

- `.update/journal.json` format 1 (fields in `docs/update-file-format.md`, "The update journal") is frozen like the envelope: every launcher ever sold reads it at start and finishes a commit from the staged files.
- A later launcher may write a higher `format`, but every format keeps `format`, `body_sha256` and `update_file` with the same meaning.
- A launcher that finds a journal it can't read (a higher format, or fields it does not know) reads only those two fields, finds the update file (the recorded path, else any file on the stick or in Downloads with that `body_sha256`), and runs the hand-off to it. The launcher in that file wrote the journal and can finish it. The notice page is shown only when no such file is here, or the journal names no `body_sha256`.

## Why

The commit renames data files and engines before launchers. If a later release changed the journal and the stick were pulled before the launcher step, the launcher left on the stick could never finish the update, and the notice ("leave the update file in Downloads and start again") would never help. Handing off needs only the two fields, which costs a later launcher nothing to keep.

The alternative, never changing the journal, would freeze the commit's design for good; this keeps it free to change behind a stable pointer to the file that can finish it.
