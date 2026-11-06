# VC++ runtime DLLs come from Microsoft's VS redist package, pinned by SHA-256

- Date: 2026-11-05
- Status: accepted (lead, 2026-11-05)

## Decision

`scripts/fetch-vcruntime.sh` downloads `Microsoft.VC.14.44.17.14.CRT.Redist.X64.base.vsix` from `download.visualstudio.microsoft.com` (found through the Visual Studio 17.14 release channel manifest), checks its SHA-256, and extracts `msvcp140.dll`, `vcruntime140.dll`, and `vcruntime140_1.dll` (14.44.35112) from `VC\Redist\MSVC\14.44.35112\x64\Microsoft.VC143.CRT`, each checked by SHA-256. Local builds and `release.yml` use the same script. The DLLs are not committed (`packaging/windows/vcruntime/.gitignore`). They are Microsoft-signed and are never re-signed.

## Why

This is the folder Microsoft documents for app-local deployment, and the files are "Distributable Code" under the Visual Studio license terms. Pinning one package keeps every build byte-identical; copying from whatever Visual Studio a CI runner has would change the files from run to run. Extracting the `vc_redist.x64.exe` installer would work too but needs extra tools to unpack a WiX bundle.

## Follow-up

Legal review: Microsoft's redistribution right is granted to licensed Visual Studio users, so confirm which VS license covers Prep Stick (Community has company-size limits). See `docs/needs-donn.md`.
